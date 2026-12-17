//! Who makes a write, for version history and the list of changes. An app without accounts
//! has one person, "You"; any other sets the signed-in person or the agent around the work.

tokio::task_local! {
    static ACTOR: String;
}

/// The longest name kept.
const MAX: usize = 80;

/// The actor of the current request.
pub fn current() -> String {
    ACTOR
        .try_with(Clone::clone)
        .unwrap_or_else(|_| "You".to_owned())
}

/// Runs `work` as `actor`: a name people recognise, the same for the same writer.
pub async fn scope<F: std::future::Future>(actor: impl Into<String>, work: F) -> F::Output {
    let actor = actor.into().trim().chars().take(MAX).collect();
    ACTOR.scope(actor, work).await
}
