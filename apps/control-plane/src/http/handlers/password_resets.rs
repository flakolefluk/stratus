//! Self-service dashboard password resets by email.

use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::invalid;
use rand::Rng;
use serde_json::json;

use crate::models::{PasswordReset, User};
use crate::services::{audit, tokens};

const TOKEN_MINUTES: i64 = 60;
const RESEND_SECONDS: i64 = 60;

fn base_url() -> String {
    std::env::var("APP_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:8000".to_string())
        .trim_end_matches('/')
        .to_string()
}

fn generate_token() -> (String, String) {
    let token: String = rand::rng()
        .sample_iter(&rand::distr::Alphanumeric)
        .take(48)
        .map(char::from)
        .collect();
    let hash = tokens::hash(&token);

    (token, hash)
}

fn encode_component(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (byte as char).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

/// Reset link, including the email the token belongs to.
pub fn reset_url(token: &str, email: &str) -> String {
    format!(
        "{}/reset-password/{token}?email={}",
        base_url(),
        encode_component(email)
    )
}

async fn find_valid(token: &str, email: &str) -> laravel::Result<Option<PasswordReset>> {
    PasswordReset::query()
        .filter(PasswordReset::token_hash.eq(tokens::hash(token)))
        .filter(PasswordReset::email.eq(email.trim().to_ascii_lowercase()))
        .filter(PasswordReset::expires_at.gt(laravel::now()))
        .first()
        .await
}

#[laravel::input]
#[validate(anyone)]
pub struct ForgotPassword {
    #[validate(required, email, max_length(255))]
    email: String,
}

#[laravel::query]
pub struct ResetLink {
    #[validate(max_length(255))]
    email: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct ResetPassword {
    #[validate(required, max_length(128))]
    token: String,
    #[validate(required, email, max_length(255))]
    email: String,
    #[validate(required, min_length(8), max_length(72))]
    password: String,
    #[validate(required)]
    password_confirmation: String,
}

pub async fn show_forgot_password(session: Session) -> Response {
    if session
        .get::<bool>(crate::http::handlers::auth::SESSION_KEY)
        .unwrap_or(false)
        || crate::http::handlers::auth::current_user_id(&session).is_some()
    {
        return Redirect::to("/").into_response();
    }

    view("auth.forgot-password", data! { sent => false, email => "" }).into_response()
}

/// Send a reset link when the email belongs to a user with a password.
/// The page always reports the same outcome so it cannot enumerate accounts.
pub async fn send_reset_link(Valid(form): Valid<ForgotPassword>) -> laravel::Result<Response> {
    let email = form.email.trim().to_ascii_lowercase();

    if let Some(user) = User::query().filter(User::email.eq(email.clone())).first().await?
        && user.password_hash.is_some()
    {
        let recent = PasswordReset::query()
            .filter(PasswordReset::email.eq(email.clone()))
            .order_by(PasswordReset::id.desc())
            .first()
            .await?;
        let cutoff: laravel::time::Timestamp = laravel::now().minus(RESEND_SECONDS.seconds()).into();
        let throttled = recent.is_some_and(|reset| reset.created_at.gt(&cutoff));

        if !throttled {
            let (token, token_hash) = generate_token();
            PasswordReset::query()
                .filter(PasswordReset::email.eq(email.clone()))
                .delete()
                .await?;
            create!(PasswordReset {
                email: email.clone(),
                token_hash,
                expires_at: laravel::now().plus(TOKEN_MINUTES.minutes()),
            })
            .await?;
            audit::record(
                "user.password_reset_requested",
                "user",
                &user.id.to_string(),
                json!({ "email": email }),
            )
            .await;

            if let Err(error) = laravel::mail::to(&user.email)
                .send(crate::mail::PasswordResetMail {
                    name: user.name.clone(),
                    url: reset_url(&token, &email),
                    expires_minutes: TOKEN_MINUTES,
                })
                .await
            {
                tracing::warn!(%error, email, "password reset email failed");
            }
        }
    }

    Ok(view("auth.forgot-password", data! { sent => true, email => form.email }).into_response())
}

pub async fn show_reset_password(
    Params(token): Params<String>,
    Query(query): Query<ResetLink>,
) -> laravel::Result<Response> {
    let Some(email) = query.email.filter(|email| !email.trim().is_empty()) else {
        return Ok(view("auth.reset-password", data! { valid => false }).into_response());
    };

    let valid = find_valid(&token, &email).await?.is_some();

    Ok(view(
        "auth.reset-password",
        data! { valid => valid, token => token, email => email },
    )
    .into_response())
}

pub async fn reset_password(Valid(form): Valid<ResetPassword>) -> laravel::Result<Response> {
    if form.password != form.password_confirmation {
        invalid!(password => "Passwords do not match.");
    }

    let Some(reset) = find_valid(&form.token, &form.email).await? else {
        invalid!(email => "This password reset token is invalid.");
    };
    let Some(mut user) = User::query()
        .filter(User::email.eq(reset.email.clone()))
        .first()
        .await?
    else {
        invalid!(email => "This password reset token is invalid.");
    };

    let password_hash: String = laravel::hash::make(&form.password).await?.into();
    let version = User::next_session_version(user.session_version);
    update!(user {
        password_hash: Some(password_hash),
        session_version: version
    })
    .await?;

    PasswordReset::query()
        .filter(PasswordReset::email.eq(reset.email.clone()))
        .delete()
        .await?;

    audit::record(
        "user.password_reset",
        "user",
        &user.id.to_string(),
        json!({ "email": reset.email, "session_version": version }),
    )
    .await;

    Ok(Redirect::to("/login?reset=1").into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_reset_urls_with_an_encoded_email() {
        let url = reset_url("abc123", "carol+lab@example.test");

        assert!(url.ends_with("/reset-password/abc123?email=carol%2Blab%40example.test"));
    }

    #[test]
    fn hashes_reset_tokens_without_storing_them() {
        let (token, hash) = generate_token();

        assert_eq!(token.len(), 48);
        assert!(token.chars().all(|character| character.is_ascii_alphanumeric()));
        assert_eq!(hash, tokens::hash(&token));
        assert_ne!(hash, token);
    }
}
