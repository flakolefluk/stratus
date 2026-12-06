// Traits are internal and used with concrete types; async fn keeps the
// orchestration code readable.
#![allow(async_fn_in_trait)]

pub mod actions;
mod app;
pub mod console;
pub mod http;
pub mod jobs;
pub mod mail;
pub mod models;
pub mod routes;
pub mod services;
pub mod support;
pub mod workflows;

pub use app::{configure, create};
