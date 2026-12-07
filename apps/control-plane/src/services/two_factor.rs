//! Email one-time codes for dashboard two-step verification.

use laravel::model::{create, update};
use laravel::prelude::*;
use rand::Rng;
use sha2::{Digest, Sha256};

use crate::models::{LoginCode, User};

const CODE_MINUTES: i64 = 10;
const RESEND_SECONDS: i64 = 60;
const MAX_ATTEMPTS: i32 = 5;

fn generate_code() -> String {
    format!("{:06}", rand::rng().random_range(0..1_000_000u32))
}

/// Hash with the app key so a database reader cannot brute-force a six-digit code.
pub fn hash_code(user_id: i64, code: &str) -> String {
    let key = std::env::var("APP_KEY").unwrap_or_default();
    hex::encode(Sha256::digest(format!("{key}:{user_id}:{code}").as_bytes()))
}

/// Issue and email a code. Returns false when a recent code was just sent.
pub async fn issue(user: &User) -> Result<bool, String> {
    let recent = LoginCode::query()
        .filter(LoginCode::user_id.eq(user.id))
        .order_by(LoginCode::id.desc())
        .first()
        .await
        .map_err(|error| error.to_string())?;
    let cutoff: laravel::time::Timestamp = laravel::now().minus(RESEND_SECONDS.seconds()).into();
    if recent.is_some_and(|code| code.created_at.gt(&cutoff)) {
        return Ok(false);
    }

    LoginCode::query()
        .filter(LoginCode::user_id.eq(user.id))
        .delete()
        .await
        .map_err(|error| error.to_string())?;

    let code = generate_code();
    create!(LoginCode {
        user_id: user.id,
        code_hash: hash_code(user.id, &code),
        attempts: 0,
        expires_at: laravel::now().plus(CODE_MINUTES.minutes()),
    })
    .await
    .map_err(|error| error.to_string())?;

    laravel::mail::to(&user.email)
        .send(crate::mail::LoginCodeMail {
            name: user.name.clone(),
            code,
            expires_minutes: CODE_MINUTES,
        })
        .await
        .map_err(|error| error.to_string())?;

    Ok(true)
}

/// Check a code, counting failures and deleting it after five.
pub async fn verify(user_id: i64, code: &str) -> Result<bool, String> {
    let Some(mut row) = LoginCode::query()
        .filter(LoginCode::user_id.eq(user_id))
        .order_by(LoginCode::id.desc())
        .first()
        .await
        .map_err(|error| error.to_string())?
    else {
        return Ok(false);
    };

    let now: laravel::time::Timestamp = laravel::now().into();
    if !row.expires_at.gt(&now) {
        let _ = row.delete().await;
        return Ok(false);
    }

    if row.code_hash != hash_code(user_id, code) {
        let attempts = row.attempts + 1;
        if attempts >= MAX_ATTEMPTS {
            let _ = row.delete().await;
        } else {
            update!(row { attempts: attempts })
                .await
                .map_err(|error| error.to_string())?;
        }
        return Ok(false);
    }

    let _ = row.delete().await;

    Ok(true)
}

/// Drop any outstanding codes, such as when two-step verification is disabled.
pub async fn clear(user_id: i64) {
    let _ = LoginCode::query().filter(LoginCode::user_id.eq(user_id)).delete().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_six_digit_codes() {
        for _ in 0..20 {
            let code = generate_code();
            assert_eq!(code.len(), 6);
            assert!(code.chars().all(|character| character.is_ascii_digit()));
        }
    }

    #[test]
    fn hashes_codes_per_user() {
        assert_eq!(hash_code(1, "123456"), hash_code(1, "123456"));
        assert_ne!(hash_code(1, "123456"), hash_code(2, "123456"));
        assert_ne!(hash_code(1, "123456"), hash_code(1, "654321"));
    }
}
