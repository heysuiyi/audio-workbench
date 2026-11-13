mod client;
mod config;
mod controller;
mod database;
mod error;
mod model;
mod repository;
mod service;
mod storage;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    config::run();
}
