//! Listen for system resume events via systemd-logind.
use futures_util::{
    Stream, StreamExt as _,
    stream::{self, BoxStream},
};

/// logind emits `PrepareForSleep(true)` before sleep and `false` after resuming.
fn woke(start: bool) -> bool {
    !start
}

/// Emits an event each time the system resumes from sleep. Ends immediately if logind is unavailable.
pub fn resumes() -> BoxStream<'static, ()> {
    stream::once(signals())
        .filter_map(|signals| async move {
            signals.map_err(|error| eprintln!("sleep/wake listener unavailable: {error}")).ok()
        })
        .flatten()
        .boxed()
}

async fn signals() -> zbus::Result<impl Stream<Item = ()>> {
    let bus = zbus::Connection::system().await?;
    let login = zbus::Proxy::new(
        &bus,
        "org.freedesktop.login1",
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
    )
    .await?;
    let signals = login.receive_signal("PrepareForSleep").await?;
    Ok(signals.filter_map(|signal| async move {
        signal.body().deserialize::<bool>().ok().filter(|start| woke(*start)).map(|_| ())
    }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_resuming_counts_as_waking() {
        assert!(super::woke(false));
        assert!(!super::woke(true), "going to sleep is not waking");
    }
}
