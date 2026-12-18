//! Receiving what the privileged worker writes to a file descriptor.

use std::{
    io::{self, PipeWriter, Read, Write},
    sync::atomic::{AtomicBool, Ordering},
    thread,
};

use super::worker::WorkerError;

/// Run `call` with the write end of a pipe and copy everything it receives to `destination`.
///
/// A failed call ends the copy at once. The worker process can still hold its duplicate of the pipe
/// after refusing, so waiting for the end of the stream would hang until that process collects it.
/// When `destination` fails, that failure is the one returned: the call then fails only because
/// nothing reads the pipe any more.
pub fn receive<T: Send>(
    destination: &mut dyn Write,
    call: impl FnOnce(&PipeWriter) -> Result<T, WorkerError> + Send,
) -> Result<T, WorkerError> {
    let (mut reader, writer) = io::pipe()?;
    let failed = AtomicBool::new(false);
    thread::scope(|scope| {
        let call = scope.spawn(|| {
            let mut writer = writer;
            let result = call(&writer);
            if result.is_err() {
                failed.store(true, Ordering::SeqCst);
                // Wake a reader that waits for data which will never come.
                let _ = writer.write_all(&[0]);
            }
            result
        });
        let copied = (|| -> io::Result<()> {
            let mut buffer = vec![0; 1024 * 1024];
            loop {
                let count = match reader.read(&mut buffer) {
                    Ok(count) => count,
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Err(error) => return Err(error),
                };
                if count == 0 || failed.load(Ordering::SeqCst) {
                    return Ok(());
                }
                destination.write_all(&buffer[..count])?;
            }
        })();
        drop(reader);
        let result = call
            .join()
            .unwrap_or_else(|_| Err(WorkerError::Refusal("The worker call panicked".to_owned())));
        copied?;
        result
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_written_arrives_before_the_result() {
        let mut received = Vec::new();
        let sent = vec![7; 3 * 1024 * 1024 + 5];
        let result = receive(&mut received, |mut pipe| {
            pipe.write_all(&sent)?;
            Ok("done")
        });
        assert_eq!(result, Ok("done"));
        assert_eq!(received, sent);
    }

    #[test]
    fn a_refusal_returns_while_another_process_still_holds_the_pipe() {
        let mut held = None;
        let result: Result<(), _> = receive(&mut Vec::new(), |pipe| {
            held = Some(pipe.try_clone()?);
            Err(WorkerError::Refusal("Wrong package".to_owned()))
        });
        assert_eq!(
            result,
            Err(WorkerError::Refusal("Wrong package".to_owned()))
        );
        assert!(held.is_some());
    }

    #[test]
    fn a_full_destination_is_the_reported_failure() {
        struct Full;
        impl Write for Full {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::Error::other("No space left"))
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let result: Result<(), _> = receive(&mut Full, |mut pipe| {
            // More than any pipe buffers: this fails once the reader is gone.
            pipe.write_all(&vec![0; 8 * 1024 * 1024])
                .map_err(|_| WorkerError::Remote("broken pipe".to_owned()))
        });
        assert_eq!(result, Err(WorkerError::Io("No space left".to_owned())));
    }
}
