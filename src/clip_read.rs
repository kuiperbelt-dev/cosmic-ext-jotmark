//! Reading the clipboard away from the window's thread. Its owner is another program, which may never answer, so a
//! read gives up after `smithay_clipboard::IDLE_LIMIT` without a new byte.

use std::borrow::Cow;
use std::io::ErrorKind;

use cosmic::iced::Task;
use cosmic::iced::clipboard::mime::AllowedMimeTypes;
use smithay_clipboard::mime::MimeType;
use smithay_clipboard::text::Text;

/// The types of `T`, as the clipboard library takes them.
struct Wanted<T>(T);

impl<T: AllowedMimeTypes> smithay_clipboard::mime::AllowedMimeTypes for Wanted<T> {
    fn allowed() -> Cow<'static, [MimeType]> {
        T::allowed()
            .iter()
            .map(|kind| MimeType::from(Cow::Owned(kind.clone())))
            .collect()
    }
}

impl<T: AllowedMimeTypes> TryFrom<(Vec<u8>, MimeType)> for Wanted<T> {
    type Error = T::Error;

    fn try_from((data, kind): (Vec<u8>, MimeType)) -> Result<Self, T::Error> {
        T::try_from((data, kind.as_ref().to_string())).map(Wanted)
    }
}

/// The clipboard's owner stopped handing over, and the read was given up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooSlow;

/// What a read found: something, nothing, or an owner that did not hand it over.
pub type Found<T> = Result<Option<T>, TooSlow>;

fn found<T>(loaded: std::io::Result<T>) -> Found<T> {
    match loaded {
        Ok(found) => Ok(Some(found)),
        Err(e) if e.kind() == ErrorKind::TimedOut => Err(TooSlow),
        Err(_) => Ok(None),
    }
}

/// Runs `load` on its own thread. Without a Wayland clipboard the toolkit's `fallback` reads.
fn away<T: Send + 'static>(
    load: fn() -> Option<Found<T>>,
    fallback: fn() -> Task<Option<T>>,
) -> Task<Found<T>> {
    Task::future(async move { tokio::task::spawn_blocking(load).await }).then(
        move |read| match read {
            Ok(Some(found)) => Task::done(found),
            Ok(None) => fallback().map(Ok),
            Err(_) => Task::done(Ok(None)),
        },
    )
}

/// What the clipboard holds of one of `T`'s types.
pub fn read_data<T: AllowedMimeTypes + Send + 'static>() -> Task<Found<T>> {
    away(
        || smithay_clipboard::load_elsewhere::<Wanted<T>>().map(|r| found(r.map(|w| w.0))),
        cosmic::iced::clipboard::read_data::<T>,
    )
}

/// The clipboard's text.
pub fn read() -> Task<Found<String>> {
    away(
        || smithay_clipboard::load_elsewhere::<Text>().map(|r| found(r.map(|t| t.0))),
        cosmic::iced::clipboard::read,
    )
}
