//! Данные, которые ядро отдаёт интерфейсу. Поля — в camelCase, как в TypeScript.

use serde::Serialize;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    pub name: String,
    pub address: String,
    pub online: Option<u32>,
    pub max_players: Option<u32>,
    pub ping_ms: Option<u32>,
    /// Время в мире: «12 мая, 3 год, 14:30»; пусто — не узнали
    pub season: String,
    pub game_version: String,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum ModState {
    /// Совпадает с сервером
    Ok,
    /// Будет скачан или обновлён
    Update,
    /// Лишний, будет удалён
    Remove,
    /// Мод игрока, включён
    Client,
    /// Выключен (мод игрока лежит в ModsDisabled, мод сборки не ставится)
    Off,
    /// Копия мода, который игра уже получит: при сверке уедет в выключенные
    Dup,
}

/// Откуда мод.
#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum EntryKind {
    Required,
    Recommended,
    Allowed,
    /// Поставлен самим игроком
    Own,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ModEntry {
    pub title: String,
    pub id: String,
    pub version: String,
    pub size_bytes: u64,
    pub state: ModState,
    pub kind: EntryKind,
    /// Имя файла — по нему управляем модами игрока
    pub file: String,
    pub about: Option<String>,
}

/// Список модов для экрана «Моды»: даже без сети — хотя бы моды игрока.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub mods: Vec<ModEntry>,
    pub error: Option<String>,
    /// Не ошибка: например, сайт не ответил и сверились по сохранённому списку
    pub notice: Option<String>,
    pub game_version: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct GameInstall {
    pub path: String,
    pub version: Option<String>,
}

/// Событие `sync-progress`: ход сверки и загрузки сборки.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SyncProgress {
    pub percent: f32,
    pub step: String,
    pub speed_mbps: f32,
    pub done: bool,
}
