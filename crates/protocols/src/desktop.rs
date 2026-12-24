//! RDP drawn inside the application, on IronRDP. A first version: screen, mouse,
//! keyboard and clipboard.
//!
//! The server certificate is checked as for the external client, and the TLS session that
//! carries the password accepts only that same certificate.

use std::{sync::Arc, time::Duration};

use ironrdp::{
    connector::{self, ConnectorResult, sspi::generator::NetworkRequest},
    graphics::image_processing::PixelFormat,
    input::{
        Database as InputState, MouseButton, MousePosition, Operation, Scancode, WheelRotations,
    },
    pdu::{
        gcc::{ConnectionType, KeyboardType},
        geometry::InclusiveRectangle,
        rdp::{capability_sets::MajorPlatformType, client_info::PerformanceFlags},
    },
    session::{ActiveStage, ActiveStageBuilder, ActiveStageOutput, image::DecodedImage},
};
use ironrdp_tokio::{FramedWrite as _, TokioFramed};
use sha2::{Digest, Sha256};
use sshh_core::Secret;
use tokio::{
    net::TcpStream,
    sync::{mpsc, oneshot},
};
use tokio_rustls::{
    TlsConnector,
    rustls::{
        self, DigitallySignedStruct, SignatureScheme,
        client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
        crypto::{CryptoProvider, aws_lc_rs},
        pki_types::{CertificateDer, ServerName, UnixTime},
    },
};
use x509_cert::der::Decode as _;

use crate::{
    BoxFuture, Context, Error, Plan, Result,
    clipboard::{Content, Shared},
    rdp,
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

/// What the user does on the remote desktop.
#[derive(Debug, Clone)]
pub enum Input {
    Move {
        x: u16,
        y: u16,
    },
    /// Button numbered as in the web: 0 left, 1 middle, 2 right.
    Button {
        button: u8,
        down: bool,
    },
    /// Positive: away from the user, or to the right.
    Wheel {
        vertical: bool,
        units: i16,
    },
    /// PC keyboard scan code, set 1.
    Key {
        code: u8,
        extended: bool,
        down: bool,
    },
    /// The window lost the keyboard: nothing must stay pressed.
    ReleaseAll,
    /// What the local clipboard holds, for the remote computer to paste.
    Clipboard(Content),
}

/// What the server shows.
#[derive(Debug)]
pub enum Update {
    Size {
        width: u16,
        height: u16,
    },
    /// A changed rectangle, four bytes (RGBA) per pixel.
    Pixels {
        x: u16,
        y: u16,
        width: u16,
        height: u16,
        rgba: Vec<u8>,
    },
    /// Copied on the remote computer.
    Clipboard(Content),
    /// With the reason, when it is an error.
    Closed(Option<String>),
}

/// A live remote desktop. Dropping `input` closes it.
pub struct Desktop {
    pub input: mpsc::Sender<Input>,
    pub updates: mpsc::Receiver<Update>,
}

/// Accepts only the certificate already approved, and only from whoever holds its key.
#[derive(Debug)]
struct Pinned {
    fingerprint: String,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        certificate: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        if fingerprint(certificate) == self.fingerprint {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General(
                "the certificate changed during the connection".into(),
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

pub(crate) fn fingerprint(certificate: &[u8]) -> String {
    Sha256::digest(certificate)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// NTLM needs no third party; Kerberos would, and is not supported yet.
struct NoKdc;

impl ironrdp_tokio::NetworkClient for NoKdc {
    async fn send(&mut self, _: &NetworkRequest) -> ConnectorResult<Vec<u8>> {
        Err(connector::custom_err!(
            "Kerberos is not supported yet",
            std::io::Error::other("no KDC")
        ))
    }
}

type Tls = TokioFramed<tokio_rustls::client::TlsStream<TcpStream>>;

fn failed(what: &str, e: impl std::fmt::Display) -> Error {
    Error::Other(format!("RDP, {what}: {e}"))
}

/// Opens the desktop of `plan`, asking `width` x `height` pixels.
pub fn open(
    plan: Plan,
    context: Context,
    width: u16,
    height: u16,
) -> BoxFuture<'static, Result<Desktop>> {
    // Boxed here, where the compiler can tell that the future may move between threads.
    Box::pin(connect(plan, context, width, height))
}

async fn connect(plan: Plan, context: Context, width: u16, height: u16) -> Result<Desktop> {
    let reached = rdp::reach(plan, &context).await?;
    let (username, password) = rdp::credentials(&reached.target, &context).await?;
    // The protocol wants an even width within these limits.
    let size = connector::DesktopSize {
        width: width.clamp(640, 4096) & !1,
        height: height.clamp(480, 2160),
    };
    let config = config(&username, &password, &reached.target.domain, size);
    let (input, inputs) = mpsc::channel(256);
    // One change waits while the previous one is drawn; the others pile up into one.
    let (updates, update_rx) = mpsc::channel(1);
    let (mut ready, opened) = oneshot::channel::<Result<()>>();
    // IronRDP's futures cannot move between threads: each desktop has a thread of its own,
    // and only messages cross.
    let runtime = tokio::runtime::Handle::current();
    std::thread::Builder::new()
        .name("sshh-rdp".into())
        .spawn(move || {
            runtime.block_on(async move {
                let (clipboard, channel) = Shared::new();
                let handshake = tokio::time::timeout(
                    CONNECT_TIMEOUT,
                    handshake(
                        &reached.host,
                        reached.port,
                        &reached.fingerprint,
                        config,
                        channel,
                    ),
                );
                let connected = tokio::select! {
                    connected = handshake => Some(connected),
                    // Whoever asked has given up.
                    () = ready.closed() => None,
                };
                match connected {
                    Some(Ok(Ok((stage, framed, image, activation)))) => {
                        if ready.send(Ok(())).is_ok() {
                            session(stage, framed, image, activation, inputs, updates, clipboard)
                                .await;
                        }
                    }
                    Some(Ok(Err(e))) => {
                        let _ = ready.send(Err(e));
                    }
                    Some(Err(_)) => {
                        let _ = ready.send(Err(Error::Timeout(reached.target.host.clone())));
                    }
                    None => {}
                }
                reached.tunnel.close().await;
            });
        })?;
    opened
        .await
        .map_err(|_| Error::Other("RDP: the connection was interrupted".into()))??;
    Ok(Desktop {
        input,
        updates: update_rx,
    })
}

async fn session(
    stage: ActiveStage,
    framed: Tls,
    image: DecodedImage,
    activation: connector::connection_activation::ConnectionActivationFactory,
    inputs: mpsc::Receiver<Input>,
    updates: mpsc::Sender<Update>,
    clipboard: Shared,
) {
    let _ = updates
        .send(Update::Size {
            width: image.width(),
            height: image.height(),
        })
        .await;
    let reason = run(
        stage, framed, image, activation, inputs, &updates, clipboard,
    )
    .await
    .err();
    let _ = updates
        .send(Update::Closed(reason.map(|e| e.to_string())))
        .await;
}

#[allow(deprecated)]
fn config(
    username: &str,
    password: &Secret,
    domain: &str,
    desktop_size: connector::DesktopSize,
) -> connector::Config {
    connector::Config {
        // IronRDP keeps its own copy, which it does not wipe.
        credentials: connector::Credentials::UsernamePassword {
            username: username.to_owned(),
            password: password.expose().to_owned(),
        },
        domain: Some(domain.to_owned()).filter(|d| !d.is_empty()),
        enable_tls: true,
        enable_credssp: true,
        // Never the old protocol: it cannot tell who the server is.
        enable_standard_rdp_security: false,
        keyboard_type: KeyboardType::IBM_ENHANCED,
        keyboard_subtype: 0,
        keyboard_layout: 0,
        keyboard_functional_keys_count: 12,
        connection_type: ConnectionType::Lan,
        ime_file_name: String::new(),
        dig_product_id: String::new(),
        desktop_size,
        monitor_layout: None,
        bitmap: None,
        client_build: 0,
        client_name: "sshh".to_owned(),
        client_dir: "C:\\Windows\\System32\\mstscax.dll".to_owned(),
        platform: if cfg!(windows) {
            MajorPlatformType::WINDOWS
        } else {
            MajorPlatformType::UNIX
        },
        // The local pointer is shown instead of the server's one.
        enable_server_pointer: false,
        request_data: None,
        autologon: true,
        enable_audio_playback: false,
        enable_audio_capture: false,
        redirect_multiple_audio_devices: false,
        audio_playback_mode: None,
        compression_type: None,
        pointer_software_rendering: false,
        multitransport_flags: None,
        support_dyn_vc_gfx_protocol: false,
        rdp_version: ironrdp::pdu::gcc::RdpVersion::V5_PLUS,
        performance_flags: PerformanceFlags::default(),
        desktop_scale_factor: 0,
        desktop_physical_size: None,
        desktop_orientation: None,
        device_scale_factor: None,
        monitor_extended_layout: None,
        relative_mouse_input: false,
        hardware_id: None,
        license_cache: None,
        timezone_info: Default::default(),
        dynamic_time_zone: None,
        alternate_shell: String::new(),
        work_dir: String::new(),
        remote_application_mode: false,
        rail_support_level: ironrdp::pdu::rdp::capability_sets::RailSupportLevel::empty(),
    }
}

async fn handshake(
    host: &str,
    port: u16,
    expected: &str,
    config: connector::Config,
    clipboard: ironrdp::cliprdr::CliprdrClient,
) -> Result<(
    ActiveStage,
    Tls,
    DecodedImage,
    connector::connection_activation::ConnectionActivationFactory,
)> {
    let tcp = TcpStream::connect((host, port)).await?;
    let client_address = tcp.local_addr()?;
    let mut framed = TokioFramed::new(tcp);
    let mut connector = connector::ClientConnector::new(config, client_address);
    connector.attach_static_channel(clipboard);
    let upgrade = ironrdp_tokio::connect_begin(&mut framed, &mut connector)
        .await
        .map_err(|e| failed("negoziazione", e.report()))?;
    let tcp = framed.into_inner_no_leftover();

    let provider = Arc::new(aws_lc_rs::default_provider());
    let mut tls = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|e| failed("TLS", e))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Pinned {
            fingerprint: expected.to_owned(),
            provider,
        }))
        .with_no_client_auth();
    // A resumed session would skip the certificate check.
    tls.resumption = rustls::client::Resumption::disabled();
    let name = ServerName::try_from(host.to_owned()).map_err(|e| failed("host name", e))?;
    let stream = TlsConnector::from(Arc::new(tls)).connect(name, tcp).await?;
    let public_key = stream
        .get_ref()
        .1
        .peer_certificates()
        .and_then(|c| c.first())
        .and_then(|c| x509_cert::Certificate::from_der(c).ok())
        .and_then(|c| {
            c.tbs_certificate()
                .subject_public_key_info()
                .subject_public_key
                .as_bytes()
                .map(<[u8]>::to_vec)
        })
        .ok_or_else(|| Error::Other("server certificate cannot be read".into()))?;

    let upgraded = ironrdp_tokio::mark_as_upgraded(upgrade, &mut connector);
    let mut framed = TokioFramed::new(stream);
    let result = ironrdp_tokio::connect_finalize(
        upgraded,
        connector,
        &mut framed,
        &mut NoKdc,
        host.to_owned().into(),
        public_key,
        None,
    )
    .await
    .and_then(connector::ConnectionOutcome::into_connected)
    .map_err(|e| failed("sign-in (user name and password?)", e.report()))?;

    let image = DecodedImage::new(
        PixelFormat::RgbA32,
        result.desktop_size.width,
        result.desktop_size.height,
    );
    let stage = ActiveStageBuilder {
        static_channels: result.static_channels,
        user_channel_id: result.user_channel_id,
        io_channel_id: result.io_channel_id,
        message_channel_id: result.message_channel_id,
        share_id: result.share_id,
        compression_type: result.compression_type,
        enable_server_pointer: result.enable_server_pointer,
        pointer_software_rendering: result.pointer_software_rendering,
    }
    .build();
    Ok((stage, framed, image, result.activation_factory))
}

fn operation(input: Input) -> Option<Operation> {
    Some(match input {
        Input::Move { x, y } => Operation::MouseMove(MousePosition { x, y }),
        Input::Button { button, down } => {
            let button = MouseButton::from_web_button(button)?;
            if down {
                Operation::MouseButtonPressed(button)
            } else {
                Operation::MouseButtonReleased(button)
            }
        }
        Input::Wheel { vertical, units } => Operation::WheelRotations(WheelRotations {
            is_vertical: vertical,
            rotation_units: units,
        }),
        Input::Key {
            code,
            extended,
            down,
        } => {
            let code = Scancode::from_u8(extended, code);
            if down {
                Operation::KeyPressed(code)
            } else {
                Operation::KeyReleased(code)
            }
        }
        Input::ReleaseAll | Input::Clipboard(_) => return None,
    })
}

fn union(a: InclusiveRectangle, b: InclusiveRectangle) -> InclusiveRectangle {
    InclusiveRectangle {
        left: a.left.min(b.left),
        top: a.top.min(b.top),
        right: a.right.max(b.right),
        bottom: a.bottom.max(b.bottom),
    }
}

fn pixels(image: &DecodedImage, area: &InclusiveRectangle) -> Update {
    let right = area.right.min(image.width().saturating_sub(1));
    let bottom = area.bottom.min(image.height().saturating_sub(1));
    let (x, y) = (area.left.min(right), area.top.min(bottom));
    let (width, height) = (right - x + 1, bottom - y + 1);
    let row = usize::from(width) * image.bytes_per_pixel();
    let mut rgba = Vec::with_capacity(row * usize::from(height));
    for line in usize::from(y)..=usize::from(bottom) {
        let start = line * image.stride() + usize::from(x) * image.bytes_per_pixel();
        rgba.extend_from_slice(&image.data()[start..start + row]);
    }
    // The fourth byte is not always set by the decoder.
    for alpha in rgba.iter_mut().skip(3).step_by(4) {
        *alpha = 255;
    }
    Update::Pixels {
        x,
        y,
        width,
        height,
        rgba,
    }
}

async fn run(
    mut stage: ActiveStage,
    mut framed: Tls,
    mut image: DecodedImage,
    activation: connector::connection_activation::ConnectionActivationFactory,
    mut inputs: mpsc::Receiver<Input>,
    updates: &mpsc::Sender<Update>,
    mut clipboard: Shared,
) -> Result<()> {
    let mut state = InputState::new();
    let mut dirty: Option<InclusiveRectangle> = None;
    loop {
        let outputs = tokio::select! {
            pdu = framed.read_pdu() => {
                let (action, payload) = pdu?;
                stage
                    .process(&mut image, action, &payload, None)
                    .map_err(|e| failed("protocollo", e.report()))?
            }
            input = inputs.recv() => {
                let Some(input) = input else { return Ok(()) };
                if let Input::Clipboard(content) = input {
                    for frame in clipboard.offer(content, &mut stage).frames {
                        framed.write_all(&frame).await?;
                    }
                    continue;
                }
                let events = match operation(input) {
                    Some(operation) => state.apply([operation]),
                    None => state.release_all(),
                };
                stage
                    .process_fastpath_input(&mut image, &events)
                    .map_err(|e| failed("input", e.report()))?
            }
            permit = updates.reserve(), if dirty.is_some() => {
                let Ok(permit) = permit else { return Ok(()) };
                if let Some(area) = dirty.take() {
                    permit.send(pixels(&image, &area));
                }
                continue;
            }
        };
        let shared = clipboard.poll(&mut stage);
        for output in outputs {
            match output {
                ActiveStageOutput::ResponseFrame(frame) => framed.write_all(&frame).await?,
                ActiveStageOutput::GraphicsUpdate(area) => {
                    dirty = Some(match dirty.take() {
                        Some(old) => union(old, area),
                        None => area,
                    });
                }
                ActiveStageOutput::Terminate(reason) => {
                    return Err(Error::Other(reason.description().to_owned()));
                }
                ActiveStageOutput::DeactivateAll => {
                    let size = reactivate(&mut stage, &mut framed, &activation).await?;
                    image = DecodedImage::new(PixelFormat::RgbA32, size.width, size.height);
                    dirty = None;
                    let sent = updates
                        .send(Update::Size {
                            width: size.width,
                            height: size.height,
                        })
                        .await;
                    if sent.is_err() {
                        return Ok(());
                    }
                }
                _ => {}
            }
        }
        // After the answers of the protocol, which the channel expects to go first.
        for frame in shared.frames {
            framed.write_all(&frame).await?;
        }
        for content in shared.received {
            if updates.send(Update::Clipboard(content)).await.is_err() {
                return Ok(());
            }
        }
    }
}

/// The server restarts the screen, for instance after the logon.
async fn reactivate(
    stage: &mut ActiveStage,
    framed: &mut Tls,
    factory: &connector::connection_activation::ConnectionActivationFactory,
) -> Result<connector::DesktopSize> {
    use connector::connection_activation::ConnectionActivationState;

    let mut sequence = factory.create();
    let mut buffer = ironrdp::pdu::WriteBuf::new();
    loop {
        let written = ironrdp_tokio::single_sequence_step_read(framed, &mut sequence, &mut buffer)
            .await
            .map_err(|e| failed("riattivazione", e.report()))?;
        if written.size().is_some() {
            framed.write_all(buffer.filled()).await?;
        }
        if let ConnectionActivationState::Finalized {
            desktop_size,
            share_id,
            enable_server_pointer,
            pointer_software_rendering,
            static_channel_chunk_size,
            ..
        } = sequence.connection_activation_state()
        {
            if !stage.reactivate(
                sequence.io_channel_id(),
                sequence.user_channel_id(),
                share_id,
                enable_server_pointer,
                pointer_software_rendering,
                static_channel_chunk_size,
            ) {
                return Err(Error::Other("RDP, invalid reactivation".into()));
            }
            return Ok(desktop_size);
        }
    }
}
