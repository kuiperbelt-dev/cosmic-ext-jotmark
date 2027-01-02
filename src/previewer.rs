//! Showing a file in cosmic-ext-previewer, which the session bus starts when asked.

use std::path::Path;
use std::time::Duration;

/// How long the previewer has to answer, the bus starting it included.
const ANSWER: Duration = Duration::from_secs(10);

/// Asks the previewer for its preview of `path`, which lies above the other windows; asked again for the file
/// it is showing, it closes. False when nothing is there to show it. A previewer that is only slow still has
/// the request, so that counts as shown.
pub async fn show(path: &Path) -> bool {
    match call(&crate::app::uri_of(path)).await {
        Ok(()) => true,
        Err(zbus::Error::InputOutput(e)) if e.kind() == std::io::ErrorKind::TimedOut => true,
        Err(_) => false,
    }
}

async fn call(uri: &str) -> zbus::Result<()> {
    let bus = zbus::connection::Builder::session()?
        .method_timeout(ANSWER)
        .build()
        .await?;
    bus.call_method(
        Some("dev.kuiperbelt.Previewer"),
        "/dev/kuiperbelt/Previewer",
        Some("dev.kuiperbelt.Previewer1"),
        "ShowFile",
        &(uri, ""),
    )
    .await
    .map(drop)
}
