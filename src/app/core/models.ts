export type View = 'home' | 'news' | 'mods' | 'settings';

export type Phase = 'idle' | 'sync' | 'launch' | 'live';

export interface ServerInfo {
  name: string;
  address: string;
  online: number | null;
  maxPlayers: number | null;
  pingMs: number | null;
  /** Время в мире: «12 мая, 3 год, 14:30»; пусто — не узнали */
  season: string;
  gameVersion: string;
}

export type ModState = 'ok' | 'update' | 'remove' | 'client' | 'off' | 'dup';

/** Откуда мод: обязательный для сервера, советуем, разрешён сервером, ваш собственный */
export type ModKind = 'required' | 'recommended' | 'allowed' | 'own';

export interface ModEntry {
  title: string;
  id: string;
  version: string;
  sizeBytes: number;
  state: ModState;
  kind: ModKind;
  /** Имя файла — по нему управляем вашими модами */
  file: string;
  /** Пара слов о моде из списка сервера */
  about: string | null;
}

/** Список модов: даже без сети — хотя бы ваши */
export interface Overview {
  mods: ModEntry[];
  error: string | null;
  /** Не ошибка: например, сайт не ответил и сверились по сохранённому списку */
  notice: string | null;
  gameVersion: string | null;
}

export interface GameInstall {
  path: string;
  version: string | null;
}

/** Аккаунт Last Hearth */
export interface User {
  id: string;
  /** Имя персонажа на сервере */
  name: string;
  account: string;
  avatar: string | null;
}

export interface AuthStatus {
  /** Вход подключён (лаунчер заведён в Logto) */
  available: boolean;
  user: User | null;
}

/** Что лаунчер включает на время игры */
export interface Boost {
  power: boolean;
  timer: boolean;
  cleanCache: boolean;
}

export interface Crash {
  /** unix-секунды */
  at: number;
  reason: string | null;
}

export interface SessionStatus {
  boost: Boost;
  powerActive: boolean;
  powerMissing: boolean;
  timer: 'works' | 'needsReboot' | 'unsupported';
  timerMs: number;
  cacheMb: number;
  lastCrash: Crash | null;
}

export interface ReportResult {
  path: string;
  sent: boolean;
}

/** Приоритет процесса игры */
export type GamePriority = 'normal' | 'above' | 'high';

export interface MemorySettings {
  auto: boolean;
  threshold: number;
}

export interface MemoryStatus {
  totalMb: number;
  availMb: number;
  load: number;
  gameRunning: boolean;
  deepAvailable: boolean;
  settings: MemorySettings;
  lastFreedMb: number | null;
  lastAgoS: number | null;
  lastAuto: boolean;
  priority: GamePriority;
}

export interface CleanResult {
  freedMb: number;
  trimmed: number;
  deep: boolean;
}

export interface SyncProgress {
  percent: number;
  step: string;
  speedMbps: number;
  done: boolean;
}

export interface Featured {
  kicker: string;
  title: string;
  titleSecond: string;
  text: string;
  action: string;
  reelTitle: string;
  reelMeta: string;
  art: string;
  artPosition?: string;
  /** Куда ведёт кнопка: страница на сайте сервера */
  url?: string;
}

export interface NewsItem {
  kicker: string;
  title: string;
  text: string;
  art: string;
  url?: string;
}

/** Запись летописи с сайта */
export interface NewsEntry {
  id: string;
  title: string;
  text: string;
  art: string | null;
  /** RFC 3339 */
  at: string;
  url: string;
}

export interface EventEntry {
  id: string;
  title: string;
  text: string;
  art: string | null;
  location: string;
  startsAt: string;
  endsAt: string | null;
  attendees: number;
  url: string;
}

export interface Chronicle {
  news: NewsEntry[];
  events: EventEntry[];
  /** Сайт недоступен — показано сохранённое */
  stale: boolean;
  error: string | null;
}

export interface LauncherInfo {
  version: string;
  /** Папка профиля сервера */
  profile: string;
  /** Прятать окно в трей на время игры */
  tray: boolean;
}

/** Новая версия лаунчера */
export interface UpdateInfo {
  version: string;
  current: string;
  notes: string | null;
}
