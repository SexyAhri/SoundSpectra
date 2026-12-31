//! Windows 原生非激活媒体浮层。宿主提供当前可见内容，并处理带会话标识的用户操作。
#![cfg(windows)]

mod island;
pub mod model;
pub mod screens;

pub use island::{Overlay, EMBEDDED_CLASS};
