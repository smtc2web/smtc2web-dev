//! 基于 mediacollector 的媒体会话采集。
//!
//! Windows SMTC 与 Linux MPRIS 的差异由 mediacollector 屏蔽，这里只保留一份
//! 跨平台的事件循环：把 `mediacollector::SessionInfo` 映射成 crate 共享的
//! `Song`，写入 `Shared` 状态供服务器/SSE 使用。

use crate::{CURRENT_APP_DISPLAY_NAME, CURRENT_APP_ID, NowPayload, Shared, Song, format_duration};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use mediacollector::{ArtworkSource, Manager, Selection};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::broadcast;

/// 序列化并广播最新状态给 `/api/now/stream` 订阅者。
fn publish_now(now_tx: Option<&broadcast::Sender<NowPayload>>, song: &Song) {
    if let Some(tx) = now_tx {
        let payload = Arc::new(serde_json::to_vec(song).unwrap_or_default());
        let _ = tx.send(payload);
    }
}

/// 运行媒体采集循环，直到进程退出。返回的错误信息用于展示初始化失败原因。
pub(crate) fn run(
    state: &Shared,
    process_filter: &str,
    now_tx: Option<&broadcast::Sender<NowPayload>>,
) -> Result<(), String> {
    let manager = Manager::new().map_err(|e| format!("{e:?}"))?;
    let selection = Selection::with_app_filter(process_filter);
    let events = manager.events();

    let mut last_song = Song::default();
    let mut last_position = None::<String>;
    // 封面按歌曲缓存 data URI，避免每轮循环重复 base64 编码。
    // mediacollector 内部已有按曲目的 artwork 缓存，这里只是省去重复编码。
    let mut cached_art: Option<(String, String)> = None;

    loop {
        let mut current_song = Song {
            last_update: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs(),
            ..Song::default()
        };

        match manager.current(&selection) {
            Some(info) => {
                *CURRENT_APP_ID.lock().unwrap() = info.app.id.clone();
                *CURRENT_APP_DISPLAY_NAME.lock().unwrap() = info.app.display_name().to_string();
                current_song.is_playing = info.status.is_playing();

                if let Some(track) = info.track.as_ref() {
                    current_song.title = track.title.clone().unwrap_or_default();
                    current_song.artist = track.artists.join(", ");
                    current_song.album = track.album.clone().unwrap_or_default();

                    let song_id =
                        format!("{}|{}|{}", current_song.title, current_song.artist, current_song.album);

                    // 封面：库已解析出字节的转成 data URI；http(s) 等 URL 不抓取。
                    match track.artwork.as_ref().map(|a| &a.source) {
                        Some(ArtworkSource::Bytes(_)) => {
                            let stale = cached_art.as_ref().is_none_or(|(id, _)| *id != song_id);
                            if stale
                                && let Some(artwork) = track.artwork.as_ref()
                                && let Some(bytes) = artwork.bytes()
                            {
                                let mime = artwork.mime().unwrap_or("image/jpeg");
                                let uri =
                                    format!("data:{};base64,{}", mime, STANDARD.encode(bytes));
                                cached_art = Some((song_id.clone(), uri));
                            }
                            current_song.album_art = cached_art
                                .as_ref()
                                .filter(|(id, _)| *id == song_id)
                                .map(|(_, uri)| uri.clone());
                        }
                        _ => {
                            if cached_art
                                .as_ref()
                                .is_some_and(|(id, _)| *id != song_id)
                            {
                                cached_art = None;
                            }
                        }
                    }

                    if let Some(duration) = track.duration.filter(|d| !d.is_zero()) {
                        let position = info.position_at(Instant::now()).unwrap_or_default();
                        let pos_secs = position.as_secs();
                        let dur_secs = duration.as_secs();
                        current_song.position = Some(format_duration(pos_secs));
                        current_song.duration = Some(format_duration(dur_secs));
                        let pct = (pos_secs as f64 * 100.0) / dur_secs as f64;
                        current_song.pct = Some((pct * 10.0).round() / 10.0);
                    }
                }
            }
            None => {
                if last_song != Song::default() || cached_art.is_some() {
                    let empty = Song::default();
                    *state.write().unwrap() = empty.clone();
                    *CURRENT_APP_ID.lock().unwrap() = String::new();
                    *CURRENT_APP_DISPLAY_NAME.lock().unwrap() = String::new();
                    last_song = empty.clone();
                    last_position = None;
                    cached_art = None;
                    publish_now(now_tx, &empty);
                }
                wait(&events, Duration::from_millis(500));
                continue;
            }
        }

        let should_update = current_song.is_playing != last_song.is_playing
            || current_song.position != last_position
            || current_song.title != last_song.title
            || current_song.artist != last_song.artist
            || current_song.album != last_song.album
            || current_song.album_art != last_song.album_art
            || current_song.last_update.saturating_sub(last_song.last_update) > 10;

        if should_update {
            *state.write().unwrap() = current_song.clone();
            last_song = current_song.clone();
            last_position = current_song.position.clone();
            publish_now(now_tx, &current_song);
        }

        let tick = if current_song.is_playing {
            Duration::from_millis(200)
        } else {
            Duration::from_millis(1000)
        };
        wait(&events, tick);
    }
}

/// 等待事件或超时，两者都唤醒主循环，兼顾即时响应与位置插值刷新。
fn wait(events: &mediacollector::EventReceiver, timeout: Duration) {
    let _ = events.recv_timeout(timeout);
}
