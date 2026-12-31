use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub source: String,
    pub artwork: Option<String>,
    pub playing: bool,
    pub can_toggle: bool,
    pub can_previous: bool,
    pub can_next: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Media {
    pub current: Option<Track>,
    pub sources: Vec<Source>,
    pub pinned: Option<String>,
    pub pending: bool,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Transport {
    Previous,
    Play,
    Pause,
    Next,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Display {
    pub id: String,
    pub label: String,
    pub primary: bool,
}

/// 工作区使用物理像素坐标，浮层尺寸按当前显示器的 DPI 换算。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub center_x: i32,
    pub top: i32,
    pub width: i32,
    pub dpi: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Island {
    pub media: Media,
    pub placement: Placement,
}

pub enum IslandAction {
    Control(String, Transport),
    OpenPanel,
}
