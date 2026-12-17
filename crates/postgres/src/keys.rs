//! Creates that are safe to send again: with a [`Key`] the second one finds what the first
//! made. For an agent whose answer got lost on the way.

use oxidt_notes_core::Id;
use sqlx::PgPool;

use crate::{
    actor,
    store::{Result, now},
};

/// How long a key is remembered.
const KEPT_MILLIS: i64 = 30 * 24 * 60 * 60 * 1000;

/// A name the writer chose for one create, and a tag of everything that create asks for.
#[derive(Debug, Clone, Copy)]
pub struct Key<'a> {
    pub key: &'a str,
    pub request: &'a str,
}

/// What a create came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Created {
    New(Id),
    /// The same create came before and made this; nothing was written now.
    Before(Id),
    /// Not made, and why.
    Refused(String),
}

/// Forgets the key that made `id`, when making it did not work out after all.
pub async fn forget(pool: &PgPool, id: Id) -> Result<()> {
    sqlx::query("DELETE FROM create_keys WHERE node_id = $1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Inside `tx` (a [`crate::store::write`]): notes that `key` makes `id`, or says what it made
/// before. Without a key every create is new.
pub(crate) async fn claim(
    tx: &mut sqlx::PgConnection,
    key: Option<Key<'_>>,
    id: Id,
) -> Result<Created> {
    let Some(Key { key, request }) = key else {
        return Ok(Created::New(id));
    };
    let actor = actor::current();
    let at = now();
    sqlx::query("DELETE FROM create_keys WHERE created_at < $1")
        .bind(at - KEPT_MILLIS)
        .execute(&mut *tx)
        .await?;
    let before: Option<(String, Id)> =
        sqlx::query_as("SELECT request, node_id FROM create_keys WHERE actor = $1 AND key = $2")
            .bind(&actor)
            .bind(key)
            .fetch_optional(&mut *tx)
            .await?;
    Ok(match before {
        Some((made, id)) if made == request => Created::Before(id),
        Some(_) => Created::Refused(
            "That key was used for something else; choose a new one for each create.".to_owned(),
        ),
        None => {
            sqlx::query(
                "INSERT INTO create_keys (actor, key, request, node_id, created_at) \
                 VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(&actor)
            .bind(key)
            .bind(request)
            .bind(id)
            .bind(at)
            .execute(&mut *tx)
            .await?;
            Created::New(id)
        }
    })
}
