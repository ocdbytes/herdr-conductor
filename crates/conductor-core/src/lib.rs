//! Core logic of herdr-conductor: the domain types and the rules applied to
//! them.
//!
//! This crate performs no I/O and does not read the environment.

pub mod agent;
pub mod briefing;
pub mod bucket;
pub mod claim;
pub mod delivery;
pub mod entry;
pub mod error;
pub mod hook;
pub mod id;
pub mod install;
pub mod member;
pub mod notice;
pub mod reconcile;
pub mod report;
pub mod repository;
pub mod time;
pub mod turn;
pub mod workspace;
