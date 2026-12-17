//! Who makes a write, for version history. An app without accounts has one person, "You"; a
//! tool call through `/mcp` is "Agent". A real app sets its signed-in user here instead.

tokio::task_local! {
    static ACTOR: &'static str;
}

/// The actor of the current request.
pub fn current() -> &'static str {
    ACTOR.try_with(|actor| *actor).unwrap_or("You")
}

/// Runs `work` as `actor`.
pub async fn scope<F: std::future::Future>(actor: &'static str, work: F) -> F::Output {
    ACTOR.scope(actor, work).await
}
