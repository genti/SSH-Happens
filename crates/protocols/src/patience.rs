//! A time limit that does not run while the person is answering a question.

use std::{
    future::Future,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use sshh_core::Secret;

use crate::{BoxFuture, HostQuestion, Prompt, Ui};

/// Wraps a [`Ui`] and remembers whether a question is pending.
pub(crate) struct Patient {
    inner: Arc<dyn Ui>,
    pending: AtomicUsize,
}

struct Pending<'a>(&'a AtomicUsize);

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Patient {
    pub(crate) fn new(inner: Arc<dyn Ui>) -> Arc<Self> {
        Arc::new(Self {
            inner,
            pending: AtomicUsize::new(0),
        })
    }

    fn begin(&self) -> Pending<'_> {
        self.pending.fetch_add(1, Ordering::SeqCst);
        Pending(&self.pending)
    }

    /// Runs `future`; `None` if it took more than `limit`, question time excluded.
    pub(crate) async fn within<F: Future>(&self, limit: Duration, future: F) -> Option<F::Output> {
        let step = (limit / 20).max(Duration::from_millis(1));
        let mut spent = Duration::ZERO;
        let mut future = std::pin::pin!(future);
        while spent < limit {
            match tokio::time::timeout(step, &mut future).await {
                Ok(output) => return Some(output),
                Err(_) if self.pending.load(Ordering::SeqCst) == 0 => spent += step,
                Err(_) => {}
            }
        }
        None
    }
}

impl Ui for Patient {
    fn confirm_host(&self, question: HostQuestion) -> BoxFuture<'_, bool> {
        Box::pin(async move {
            let _pending = self.begin();
            self.inner.confirm_host(question).await
        })
    }

    fn ask(&self, prompt: Prompt) -> BoxFuture<'_, Option<Secret>> {
        Box::pin(async move {
            let _pending = self.begin();
            self.inner.ask(prompt).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Slow;

    impl Ui for Slow {
        fn confirm_host(&self, _: HostQuestion) -> BoxFuture<'_, bool> {
            Box::pin(async { true })
        }
        fn ask(&self, _: Prompt) -> BoxFuture<'_, Option<Secret>> {
            Box::pin(async {
                tokio::time::sleep(Duration::from_millis(200)).await;
                None
            })
        }
    }

    #[tokio::test]
    async fn silence_times_out_but_waiting_for_the_user_does_not() {
        let patient = Patient::new(Arc::new(Slow));
        let limit = Duration::from_millis(100);
        let silent = tokio::time::sleep(Duration::from_secs(30));
        assert!(patient.within(limit, silent).await.is_none());
        let prompt = Prompt {
            message: String::new(),
            secret: true,
        };
        assert!(patient.within(limit, patient.ask(prompt)).await.is_some());
    }
}
