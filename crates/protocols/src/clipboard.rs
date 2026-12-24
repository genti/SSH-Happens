//! The clipboard shared with a remote desktop: text, images and files, in both directions.
//!
//! Local content is only announced: it leaves when the remote computer pastes it. What is
//! copied over there arrives at once. Everything the server sends is checked like input.

use std::{
    fs::{self, File},
    io::{Read as _, Seek as _, SeekFrom, Write as _},
    path::{Path, PathBuf},
    sync::mpsc,
};

use ironrdp::{
    cliprdr::{
        Client, CliprdrClient, CliprdrSvcMessages,
        backend::CliprdrBackend,
        pdu::{
            ClipboardFileAttributes, ClipboardFormat, ClipboardFormatId,
            ClipboardGeneralCapabilityFlags, FileContentsFlags, FileContentsRequest,
            FileContentsResponse, FileDescriptor, FormatDataRequest, FormatDataResponse,
            LockDataId, OwnedFormatDataResponse,
        },
    },
    core::impl_as_any,
    session::ActiveStage,
};
use sha2::{Digest, Sha256};
use sshh_core::Secret;

/// The largest message accepted from the server: enough for a 4K picture.
const MAX_MESSAGE: usize = 64 * 1024 * 1024;
const MAX_FILES: usize = 1000;
/// Files are fetched as soon as they are copied over there, so there is a limit.
pub const MAX_DOWNLOAD: u64 = 500 * 1024 * 1024;
const CHUNK: u32 = 512 * 1024;
const FILE_LIST: &str = "FileGroupDescriptorW";

#[derive(Clone, PartialEq, Eq)]
pub enum Content {
    Text(Secret),
    /// Four bytes (RGBA) per pixel, top row first.
    Image {
        width: usize,
        height: usize,
        rgba: Vec<u8>,
    },
    /// Files and folders on this computer.
    Files(Vec<PathBuf>),
}

impl std::fmt::Debug for Content {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the content: it may be a password.
        f.write_str(match self {
            Content::Text(_) => "Content::Text",
            Content::Image { .. } => "Content::Image",
            Content::Files(_) => "Content::Files",
        })
    }
}

impl Content {
    /// Tells apart two contents without keeping them.
    pub fn fingerprint(&self) -> [u8; 32] {
        let mut hash = Sha256::new();
        match self {
            Content::Text(text) => {
                hash.update(b"t");
                hash.update(text.expose());
            }
            Content::Image { width, rgba, .. } => {
                hash.update(b"i");
                hash.update(width.to_le_bytes());
                hash.update(rgba);
            }
            Content::Files(paths) => {
                for path in paths {
                    hash.update(b"f");
                    hash.update(path.as_os_str().as_encoded_bytes());
                }
            }
        }
        hash.finalize().into()
    }
}

/// A picture as Windows puts it on the clipboard (`CF_DIB`).
fn to_dib(width: usize, height: usize, rgba: &[u8]) -> Option<Vec<u8>> {
    let size = width.checked_mul(height)?.checked_mul(4)?;
    if rgba.len() != size || size == 0 || size > MAX_MESSAGE - 40 {
        return None;
    }
    let mut dib = Vec::with_capacity(40 + size);
    dib.extend_from_slice(&40u32.to_le_bytes());
    dib.extend_from_slice(&i32::try_from(width).ok()?.to_le_bytes());
    dib.extend_from_slice(&i32::try_from(height).ok()?.to_le_bytes());
    dib.extend_from_slice(&1u16.to_le_bytes());
    dib.extend_from_slice(&32u16.to_le_bytes());
    // No compression, then the size and four fields nobody needs.
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&u32::try_from(size).ok()?.to_le_bytes());
    dib.extend_from_slice(&[0; 16]);
    // Bottom row first, blue first.
    for row in rgba.chunks_exact(width * 4).rev() {
        for p in row.as_chunks::<4>().0 {
            dib.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    Some(dib)
}

fn from_dib(dib: &[u8]) -> Option<Content> {
    let word = |at: usize| Some(u32::from_le_bytes(dib.get(at..at + 4)?.try_into().ok()?));
    let header = word(0)? as usize;
    let width = word(4)?.cast_signed();
    let height = word(8)?.cast_signed();
    let bits = word(12)? >> 16;
    let compression = word(16)?;
    let colors = word(32)? as usize;
    if !(40..=124).contains(&header)
        || !(1..=16384).contains(&width)
        || !(1..=16384).contains(&height.unsigned_abs())
        || !matches!(bits, 24 | 32)
        || !matches!(compression, 0 | 3)
        || colors != 0
    {
        return None;
    }
    let (width, rows) = (width as usize, height.unsigned_abs() as usize);
    let stride = (width * bits as usize).div_ceil(32) * 4;
    // With bit fields, a short header is followed by the three masks.
    let start = if compression == 3 && header == 40 {
        header + 12
    } else {
        header
    };
    let pixels = dib.get(start..start.checked_add(stride.checked_mul(rows)?)?)?;
    let bytes = bits as usize / 8;
    let mut rgba = Vec::with_capacity(width * rows * 4);
    for y in 0..rows {
        let line = if height > 0 { rows - 1 - y } else { y };
        for p in pixels[line * stride..][..width * bytes].chunks_exact(bytes) {
            rgba.extend_from_slice(&[p[2], p[1], p[0], p.get(3).copied().unwrap_or(255)]);
        }
    }
    // Many programs leave the fourth byte empty.
    if rgba.iter().skip(3).step_by(4).all(|&a| a == 0) {
        rgba.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
    }
    Some(Content::Image {
        width,
        height: rows,
        rgba,
    })
}

/// What is offered to the server: the description of each entry and where it is here.
fn offer_files(roots: &[PathBuf]) -> Vec<(FileDescriptor, PathBuf)> {
    fn walk(path: &Path, parent: Option<&str>, found: &mut Vec<(FileDescriptor, PathBuf)>) {
        if found.len() >= MAX_FILES {
            return;
        }
        // Links are not followed: they could lead anywhere.
        let (Ok(meta), Some(name)) = (fs::symlink_metadata(path), path.file_name()) else {
            return;
        };
        let Some(name) = name.to_str() else { return };
        let wire = parent.map_or(0, |p| p.encode_utf16().count() + 1) + name.encode_utf16().count();
        // Longer names do not fit in the message.
        if wire > 259 || name.contains('\\') || !(meta.is_dir() || meta.is_file()) {
            return;
        }
        let mut entry = FileDescriptor::new(name);
        if let Some(parent) = parent {
            entry = entry.with_relative_path(parent);
        }
        entry = if meta.is_dir() {
            entry.with_attributes(ClipboardFileAttributes::DIRECTORY)
        } else {
            entry
                .with_attributes(ClipboardFileAttributes::NORMAL)
                .with_file_size(meta.len())
        };
        found.push((entry, path.to_owned()));
        if meta.is_dir() {
            let inside = parent.map_or_else(|| name.to_owned(), |p| format!("{p}\\{name}"));
            let mut children: Vec<_> = fs::read_dir(path)
                .into_iter()
                .flatten()
                .filter_map(|e| Some(e.ok()?.path()))
                .collect();
            children.sort();
            for child in children {
                walk(&child, Some(&inside), found);
            }
        }
    }
    let mut found = Vec::new();
    for root in roots {
        walk(root, None, &mut found);
    }
    found
}

/// Where an entry of the server goes, inside the download folder. `None`: a name that would
/// lead outside of it.
fn inside(entry: &FileDescriptor) -> Option<PathBuf> {
    let parents = entry.relative_path.as_deref().unwrap_or_default();
    let mut path = PathBuf::new();
    for part in parents
        .split(['\\', '/'])
        .filter(|p| !p.is_empty())
        .chain([entry.name.as_str()])
    {
        if matches!(part, "" | "." | "..") || part.contains(['/', '\\', '\0']) {
            return None;
        }
        path.push(part);
    }
    Some(path)
}

fn is_dir(entry: &FileDescriptor) -> bool {
    entry
        .attributes
        .is_some_and(|a| a.contains(ClipboardFileAttributes::DIRECTORY))
}

/// Files being fetched from the server, one piece at a time.
struct Download {
    dir: tempfile::TempDir,
    /// Position in the server's list, description and destination of what is still missing.
    queue: std::collections::VecDeque<(i32, FileDescriptor, PathBuf)>,
    open: Option<(File, u64)>,
    roots: Vec<PathBuf>,
    stream: u32,
    total: u64,
}

#[derive(Debug)]
enum Event {
    WantsOurList,
    Accepted,
    Capabilities(ClipboardGeneralCapabilityFlags),
    Offered(Vec<ClipboardFormat>),
    Wanted(ClipboardFormatId),
    Data(Option<Vec<u8>>),
    FileList(Vec<FileDescriptor>),
    FileWanted(FileContentsRequest),
    Chunk(u32, Option<Vec<u8>>),
}

#[derive(Debug)]
struct Backend(mpsc::Sender<Event>);

impl_as_any!(Backend);

impl CliprdrBackend for Backend {
    fn max_message_size(&self) -> Option<usize> {
        Some(MAX_MESSAGE)
    }
    fn temporary_directory(&self) -> &str {
        ""
    }
    fn client_capabilities(&self) -> ClipboardGeneralCapabilityFlags {
        ClipboardGeneralCapabilityFlags::USE_LONG_FORMAT_NAMES
            | ClipboardGeneralCapabilityFlags::STREAM_FILECLIP_ENABLED
            | ClipboardGeneralCapabilityFlags::FILECLIP_NO_FILE_PATHS
    }
    fn on_ready(&mut self) {}
    fn on_request_format_list(&mut self) {
        let _ = self.0.send(Event::WantsOurList);
    }
    fn on_format_list_response(&mut self, _: bool) {
        let _ = self.0.send(Event::Accepted);
    }
    fn on_process_negotiated_capabilities(&mut self, flags: ClipboardGeneralCapabilityFlags) {
        let _ = self.0.send(Event::Capabilities(flags));
    }
    fn on_remote_copy(&mut self, formats: &[ClipboardFormat]) {
        let _ = self.0.send(Event::Offered(formats.to_vec()));
    }
    fn on_format_data_request(&mut self, request: FormatDataRequest) {
        let _ = self.0.send(Event::Wanted(request.format));
    }
    fn on_format_data_response(&mut self, response: FormatDataResponse<'_>) {
        let data = (!response.is_error()).then(|| response.data().to_vec());
        let _ = self.0.send(Event::Data(data));
    }
    fn on_file_contents_request(&mut self, request: FileContentsRequest) {
        let _ = self.0.send(Event::FileWanted(request));
    }
    fn on_file_contents_response(&mut self, response: FileContentsResponse<'_>) {
        let data = (!response.is_error()).then(|| response.data().to_vec());
        let _ = self.0.send(Event::Chunk(response.stream_id(), data));
    }
    fn on_lock(&mut self, _: LockDataId) {}
    fn on_unlock(&mut self, _: LockDataId) {}
    fn on_remote_file_list(&mut self, files: &[FileDescriptor], _: Option<u32>) {
        let _ = self.0.send(Event::FileList(files.to_vec()));
    }
}

/// What must go on the wire and what has arrived, after the channel has spoken.
#[derive(Default)]
pub(crate) struct Outcome {
    pub frames: Vec<Vec<u8>>,
    pub received: Vec<Content>,
}

/// The client side of the clipboard of one desktop.
pub(crate) struct Shared {
    events: mpsc::Receiver<Event>,
    ready: bool,
    local: Option<Content>,
    /// What was last seen in either direction, not to send back what has just arrived.
    last: Option<[u8; 32]>,
    offered: Vec<(FileDescriptor, PathBuf)>,
    /// The formats asked to the server, in order: its answers carry no name.
    asked: std::collections::VecDeque<ClipboardFormatId>,
    file_list: Option<ClipboardFormatId>,
    files_allowed: bool,
    download: Option<Download>,
    /// Kept while what it holds may still be pasted.
    kept: Option<tempfile::TempDir>,
}

impl Shared {
    pub(crate) fn new() -> (Self, CliprdrClient) {
        let (send, events) = mpsc::channel();
        let shared = Self {
            events,
            ready: false,
            local: None,
            last: None,
            offered: Vec::new(),
            asked: Default::default(),
            file_list: None,
            files_allowed: false,
            download: None,
            kept: None,
        };
        (shared, CliprdrClient::new(Box::new(Backend(send))))
    }

    /// The local clipboard holds this now.
    pub(crate) fn offer(&mut self, content: Content, stage: &mut ActiveStage) -> Outcome {
        let mut outcome = Outcome::default();
        let fingerprint = content.fingerprint();
        if self.last != Some(fingerprint) {
            self.last = Some(fingerprint);
            self.local = Some(content);
            if self.ready {
                self.announce(stage, &mut outcome);
            }
        }
        outcome
    }

    fn send(
        stage: &mut ActiveStage,
        outcome: &mut Outcome,
        call: impl FnOnce(&mut CliprdrClient) -> Option<CliprdrSvcMessages<Client>>,
    ) {
        // The server may have no clipboard at all: then nothing is sent.
        let Some(channel) = stage.get_svc_processor_mut::<CliprdrClient>() else {
            return;
        };
        if let Some(messages) = call(channel)
            && let Ok(frame) = stage.process_svc_processor_messages(messages)
        {
            outcome.frames.push(frame);
        }
    }

    fn announce(&mut self, stage: &mut ActiveStage, outcome: &mut Outcome) {
        match &self.local {
            Some(Content::Files(roots)) if self.files_allowed => {
                self.offered = offer_files(roots);
                let list = self.offered.iter().map(|(d, _)| d.clone()).collect();
                Self::send(stage, outcome, |c| c.initiate_file_copy(list).ok());
            }
            other => {
                let formats = match other {
                    Some(Content::Text(_)) => vec![ClipboardFormatId::CF_UNICODETEXT],
                    Some(Content::Image { .. }) => vec![ClipboardFormatId::CF_DIB],
                    _ => vec![],
                };
                let formats: Vec<_> = formats.into_iter().map(ClipboardFormat::new).collect();
                Self::send(stage, outcome, |c| c.initiate_copy(&formats).ok());
            }
        }
    }

    fn ask(&mut self, format: ClipboardFormatId, stage: &mut ActiveStage, outcome: &mut Outcome) {
        self.asked.push_back(format);
        Self::send(stage, outcome, |c| c.initiate_paste(format).ok());
    }

    /// The answer to a paste of the local computer.
    fn data(&self, format: ClipboardFormatId) -> OwnedFormatDataResponse {
        match &self.local {
            Some(Content::Text(text)) if format == ClipboardFormatId::CF_UNICODETEXT => {
                let windows = text.expose().replace("\r\n", "\n").replace('\n', "\r\n");
                OwnedFormatDataResponse::new_unicode_string(&windows)
            }
            Some(Content::Image {
                width,
                height,
                rgba,
            }) if format == ClipboardFormatId::CF_DIB => match to_dib(*width, *height, rgba) {
                Some(dib) => OwnedFormatDataResponse::new_data(dib),
                None => OwnedFormatDataResponse::new_error(),
            },
            _ => OwnedFormatDataResponse::new_error(),
        }
    }

    /// A piece of an offered file, only among those announced.
    fn piece(&self, request: &FileContentsRequest) -> FileContentsResponse<'static> {
        let id = request.stream_id;
        let read = || {
            let (entry, path) = self.offered.get(usize::try_from(request.index).ok()?)?;
            if is_dir(entry) {
                return None;
            }
            if request.flags.contains(FileContentsFlags::SIZE) {
                return Some(FileContentsResponse::new_size_response(
                    id,
                    entry.file_size?,
                ));
            }
            let mut file = File::open(path).ok()?;
            file.seek(SeekFrom::Start(request.position)).ok()?;
            let mut data = Vec::new();
            file.take(u64::from(request.requested_size.min(4 * 1024 * 1024)))
                .read_to_end(&mut data)
                .ok()?;
            Some(FileContentsResponse::new_data_response(id, data))
        };
        read().unwrap_or_else(|| FileContentsResponse::new_error(id))
    }

    /// Prepares the folder for what the server has copied; `None` if it is not acceptable.
    fn plan(files: &[FileDescriptor]) -> Option<Download> {
        let total: u64 = files
            .iter()
            .filter_map(|f| f.file_size)
            .fold(0, u64::saturating_add);
        if files.is_empty() || files.len() > MAX_FILES || total > MAX_DOWNLOAD {
            return None;
        }
        // Readable by this user only.
        let dir = tempfile::Builder::new()
            .prefix("sshh-clipboard-")
            .tempdir()
            .ok()?;
        let mut queue = std::collections::VecDeque::new();
        let mut roots = Vec::new();
        for (index, entry) in files.iter().enumerate() {
            let relative = inside(entry)?;
            let target = dir.path().join(&relative);
            let root = dir.path().join(relative.components().next()?);
            if !roots.contains(&root) {
                roots.push(root);
            }
            if is_dir(entry) {
                fs::create_dir_all(&target).ok()?;
            } else {
                fs::create_dir_all(target.parent()?).ok()?;
                queue.push_back((i32::try_from(index).ok()?, entry.clone(), target));
            }
        }
        Some(Download {
            dir,
            queue,
            open: None,
            roots,
            stream: 0,
            total: 0,
        })
    }

    /// Asks the next piece, or hands over the files once they are all here.
    fn fetch(&mut self, stage: &mut ActiveStage, outcome: &mut Outcome) {
        let Some(download) = &mut self.download else {
            return;
        };
        while let Some((index, entry, target)) = download.queue.front() {
            let index = *index;
            if download.open.is_none() {
                let Ok(file) = File::create_new(target) else {
                    self.download = None;
                    return;
                };
                if entry.file_size == Some(0) {
                    download.queue.pop_front();
                    continue;
                }
                download.open = Some((file, 0));
            }
            let position = download.open.as_ref().map_or(0, |(_, at)| *at);
            let left = entry
                .file_size
                .map_or(u64::from(CHUNK), |size| size - position);
            download.stream = download.stream.wrapping_add(1);
            let request = FileContentsRequest {
                stream_id: download.stream,
                index,
                flags: FileContentsFlags::RANGE,
                position,
                requested_size: CHUNK.min(u32::try_from(left).unwrap_or(CHUNK)),
                data_id: None,
            };
            Self::send(stage, outcome, |c| c.request_file_contents(request).ok());
            return;
        }
        if let Some(done) = self.download.take() {
            let content = Content::Files(done.roots);
            self.last = Some(content.fingerprint());
            self.local = None;
            self.kept = Some(done.dir);
            outcome.received.push(content);
        }
    }

    /// Writes a piece; `false` when the transfer cannot go on.
    fn store(&mut self, stream: u32, data: Option<Vec<u8>>) -> bool {
        let Some(download) = &mut self.download else {
            return false;
        };
        // An answer to an abandoned transfer.
        if stream != download.stream {
            return false;
        }
        let (Some(data), Some((file, position)), Some((_, entry, _))) =
            (data, &mut download.open, download.queue.front())
        else {
            self.download = None;
            return false;
        };
        *position += data.len() as u64;
        download.total += data.len() as u64;
        let complete = match entry.file_size {
            Some(size) => *position >= size,
            None => data.len() < CHUNK as usize,
        };
        let wrong = download.total > MAX_DOWNLOAD
            || entry.file_size.is_some_and(|size| *position > size)
            || (data.is_empty() && !complete)
            || file.write_all(&data).is_err();
        if wrong {
            self.download = None;
            return false;
        }
        if complete {
            download.open = None;
            download.queue.pop_front();
        }
        true
    }

    /// To be called after every message of the server.
    pub(crate) fn poll(&mut self, stage: &mut ActiveStage) -> Outcome {
        let mut outcome = Outcome::default();
        while let Ok(event) = self.events.try_recv() {
            match event {
                // The sequence opens with our list, even an empty one.
                Event::WantsOurList => {
                    Self::send(stage, &mut outcome, |c| c.initiate_copy(&[]).ok());
                }
                Event::Accepted => {
                    if !self.ready {
                        self.ready = true;
                        if self.local.is_some() {
                            self.announce(stage, &mut outcome);
                        }
                    }
                }
                Event::Capabilities(flags) => {
                    self.files_allowed =
                        flags.contains(ClipboardGeneralCapabilityFlags::STREAM_FILECLIP_ENABLED);
                }
                Event::Offered(formats) => {
                    // What was copied before is gone.
                    self.download = None;
                    self.local = None;
                    self.last = None;
                    self.file_list = formats
                        .iter()
                        .find(|f| f.name.as_ref().is_some_and(|n| n.value() == FILE_LIST))
                        .map(|f| f.id);
                    let has = |id| formats.iter().any(|f| f.id == id);
                    let wanted = self.file_list.or_else(|| {
                        [ClipboardFormatId::CF_UNICODETEXT, ClipboardFormatId::CF_DIB]
                            .into_iter()
                            .find(|&id| has(id))
                    });
                    if let Some(format) = wanted {
                        self.ask(format, stage, &mut outcome);
                    }
                }
                Event::Wanted(format) => {
                    let response = self.data(format);
                    Self::send(stage, &mut outcome, |c| c.submit_format_data(response).ok());
                }
                Event::Data(data) => {
                    let format = self.asked.pop_front();
                    let content = data.and_then(|data| match format? {
                        ClipboardFormatId::CF_UNICODETEXT => {
                            let text = FormatDataResponse::new_data(data)
                                .to_unicode_string()
                                .ok()?;
                            Some(Content::Text(Secret::new(text.replace("\r\n", "\n"))))
                        }
                        ClipboardFormatId::CF_DIB => from_dib(&data),
                        // The list of files arrives as an event of its own.
                        _ => None,
                    });
                    if let Some(content) = content {
                        self.last = Some(content.fingerprint());
                        outcome.received.push(content);
                    }
                }
                Event::FileList(files) => {
                    // The answer with the list was consumed by the channel itself.
                    self.asked.retain(|&f| Some(f) != self.file_list);
                    self.download = Self::plan(&files);
                    self.fetch(stage, &mut outcome);
                }
                Event::FileWanted(request) => {
                    let response = self.piece(&request);
                    Self::send(stage, &mut outcome, |c| {
                        c.submit_file_contents(response).ok()
                    });
                }
                Event::Chunk(stream, data) => {
                    if self.store(stream, data) {
                        self.fetch(stage, &mut outcome);
                    }
                }
            }
        }
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_survives_the_round_trip() {
        let rgba = vec![1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 128, 10, 11, 12, 255];
        let dib = to_dib(2, 2, &rgba).unwrap();
        assert_eq!(
            from_dib(&dib),
            Some(Content::Image {
                width: 2,
                height: 2,
                rgba
            })
        );
    }

    #[test]
    fn a_broken_picture_is_refused() {
        let dib = to_dib(2, 2, &[255; 16]).unwrap();
        assert_eq!(from_dib(&dib[..dib.len() - 1]), None);
        assert_eq!(from_dib(&[]), None);
        let mut huge = dib.clone();
        huge[4..8].copy_from_slice(&1_000_000i32.to_le_bytes());
        assert_eq!(from_dib(&huge), None);
    }

    #[test]
    fn names_of_the_server_stay_inside_the_folder() {
        let entry = |name: &str, parent: Option<&str>| {
            let mut e = FileDescriptor::new(name);
            e.relative_path = parent.map(str::to_owned);
            inside(&e)
        };
        assert_eq!(
            entry("a.txt", Some("dir\\sub")),
            Some("dir/sub/a.txt".into())
        );
        for (name, parent) in [
            ("..", None),
            ("a", Some("..")),
            ("a", Some("dir\\..\\..")),
            ("../a", None),
            ("/etc/passwd", None),
            ("", None),
        ] {
            assert_eq!(entry(name, parent), None, "{parent:?} {name}");
        }
    }

    #[test]
    fn folders_are_offered_with_their_content_and_links_are_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("cartella");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("uno.txt"), "abc").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("/etc", root.join("link")).unwrap();
        let found = offer_files(std::slice::from_ref(&root));
        let names: Vec<_> = found
            .iter()
            .map(|(d, _)| (d.relative_path.clone(), d.name.clone(), d.file_size))
            .collect();
        assert_eq!(
            names,
            [
                (None, "cartella".to_owned(), None),
                (Some("cartella".to_owned()), "uno.txt".to_owned(), Some(3)),
            ]
        );
    }

    #[test]
    fn too_much_is_not_downloaded() {
        let big = FileDescriptor::new("a").with_file_size(MAX_DOWNLOAD + 1);
        assert!(Shared::plan(&[big]).is_none());
        assert!(Shared::plan(&[FileDescriptor::new("..")]).is_none());
    }

    #[test]
    fn the_content_is_never_printed() {
        let text = Content::Text(Secret::new("segreto"));
        assert_eq!(format!("{text:?}"), "Content::Text");
    }
}
