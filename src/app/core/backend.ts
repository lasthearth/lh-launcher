import { Injectable } from '@angular/core';
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

import type { Chronicle, LauncherInfo, UpdateInfo, AuthStatus, User, Boost, CleanResult, Crash, GameInstall, GamePriority, ReportResult, SessionStatus, MemorySettings, MemoryStatus, ModEntry, Overview, ServerInfo, SyncProgress } from './models';

/** Запущены ли мы внутри Tauri (а не в обычном браузере через `ng serve`). */
export const inTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

/**
 * Связь с ядром на Rust. Вне Tauri отдаёт заглушки, чтобы интерфейс можно было
 * смотреть и верстать в браузере.
 */
@Injectable({ providedIn: 'root' })
export class Backend {
  serverInfo(): Promise<ServerInfo> {
    return inTauri ? invoke('server_info') : Promise.resolve(MOCK_SERVER);
  }

  /** Летопись и ближайшие события с сайта сервера. */
  chronicle(): Promise<Chronicle> {
    return inTauri ? invoke('chronicle') : Promise.resolve(MOCK_CHRONICLE);
  }

  /** Открыть страницу сайта сервера в браузере. */
  openLink(url: string): Promise<void> {
    return inTauri ? invoke('open_link', { url }) : Promise.resolve(void window.open(url, '_blank'));
  }

  /** Список модов. `fresh` — не брать список сервера из кеша. */
  modpack(fresh = false): Promise<Overview> {
    return inTauri ? invoke('modpack', { fresh }) : Promise.resolve(mockOverview());
  }

  detectGame(): Promise<GameInstall | null> {
    return inTauri ? invoke('detect_game') : Promise.resolve({ path: 'C:\\Games\\Vintagestory', version: '1.22.7' });
  }

  /** Включить или выключить мод из списка разрешённых сервером. */
  setModEnabled(id: string, enabled: boolean): Promise<Overview> {
    if (inTauri) return invoke('set_mod_enabled', { id, enabled });
    const m = mockMods.find((x) => x.id === id && x.kind !== 'own');
    if (m) m.state = enabled ? 'update' : 'off';
    return Promise.resolve(mockOverview());
  }

  /** Ваш мод: включить или выключить. */
  setOwnModEnabled(file: string, enabled: boolean): Promise<Overview> {
    if (inTauri) return invoke('set_own_mod_enabled', { file, enabled });
    const m = mockMods.find((x) => x.file === file && x.kind === 'own');
    if (m) m.state = enabled ? 'client' : 'off';
    return Promise.resolve(mockOverview());
  }

  /** Ваш мод — в корзину. */
  removeOwnMod(file: string): Promise<Overview> {
    if (inTauri) return invoke('remove_own_mod', { file });
    mockMods = mockMods.filter((x) => !(x.file === file && x.kind === 'own'));
    return Promise.resolve(mockOverview());
  }

  /** Окно выбора файлов модов; null — если передумали. */
  async pickModFiles(): Promise<string[] | null> {
    if (!inTauri) return ['C:\\Users\\Игрок\\Downloads\\BetterCrates-1.9.0.zip'];
    const picked = await invoke<string[] | string | null>('plugin:dialog|open', {
      options: { title: 'Выберите моды', multiple: true, filters: [{ name: 'Моды Vintage Story', extensions: ['zip', 'dll', 'cs'] }] },
    });
    return picked === null ? null : Array.isArray(picked) ? picked : [picked];
  }

  addOwnMods(paths: string[]): Promise<Overview> {
    if (inTauri) return invoke('add_own_mods', { paths });
    for (const p of paths) {
      const file = p.split('\\').pop() ?? p;
      mockMods.push({ title: file.replace(/\.zip$/i, ''), id: '', version: '', sizeBytes: 2.3 * MB, state: 'client', kind: 'own', file, about: null });
    }
    return Promise.resolve(mockOverview());
  }

  memoryStatus(): Promise<MemoryStatus> {
    return inTauri ? invoke('memory_status') : Promise.resolve({ ...MOCK_MEMORY, settings: { ...mockMemorySettings }, priority: mockPriority });
  }

  memoryClean(): Promise<CleanResult> {
    return inTauri ? invoke('memory_clean') : Promise.resolve({ freedMb: 1240, trimmed: 118, deep: false });
  }

  authStatus(): Promise<AuthStatus> {
    return inTauri ? invoke('auth_status') : Promise.resolve({ available: true, user: mockUser });
  }

  /** Вход через браузер; промис ждёт, пока игрок подтвердит. */
  authLogin(): Promise<User> {
    if (inTauri) return invoke('auth_login');
    return new Promise((resolve) => setTimeout(() => resolve((mockUser = { id: 'u42', name: 'Ингвар Рыжий', account: 'ingvar', avatar: null })), 1500));
  }

  /** Открыть страницу входа ещё раз — если браузер не появился. */
  authReopen(): Promise<void> {
    return inTauri ? invoke('auth_reopen') : Promise.resolve();
  }

  /** Ссылка на страницу входа, пока идёт вход. */
  authLoginUrl(): Promise<string | null> {
    return inTauri ? invoke('auth_login_url') : Promise.resolve('https://logto.lasthearth.ru/oidc/auth?mock');
  }

  authCancel(): Promise<void> {
    return inTauri ? invoke('auth_cancel') : Promise.resolve();
  }

  authLogout(): Promise<void> {
    mockUser = null;
    return inTauri ? invoke('auth_logout') : Promise.resolve();
  }

  sessionStatus(): Promise<SessionStatus> {
    return inTauri ? invoke('session_status') : Promise.resolve({ ...mockSession, boost: { ...mockSession.boost } });
  }

  setBoost(boost: Boost): Promise<SessionStatus> {
    if (!inTauri) {
      mockSession.boost = boost;
      return this.sessionStatus();
    }
    return invoke('set_boost', { boost });
  }

  /** Очистить кеш игры; сколько МБ освободили. */
  cleanGameCache(): Promise<number> {
    if (!inTauri) {
      const mb = mockSession.cacheMb;
      mockSession.cacheMb = 0;
      return Promise.resolve(mb);
    }
    return invoke('clean_game_cache');
  }

  /** Собрать отчёт о вылете и отправить, если есть куда. */
  crashReport(send: boolean): Promise<ReportResult> {
    return inTauri ? invoke('crash_report', { send }) : Promise.resolve({ path: 'C:\\…\\Reports\\report.zip', sent: false });
  }

  dismissCrash(): Promise<void> {
    return inTauri ? invoke('dismiss_crash') : Promise.resolve();
  }

  /** Игра вылетела. В браузере для вёрстки: открыть страницу с ?crash. */
  async onCrash(fn: (c: Crash) => void): Promise<UnlistenFn> {
    if (inTauri) return listen<Crash>('game-crashed', (e) => fn(e.payload));
    const id = setTimeout(() => {
      if (location.search.includes('crash')) fn({ at: Date.now() / 1000 - 60, reason: 'System.NullReferenceException: Object reference not set to an instance of an object.' });
    }, 1200);
    return () => clearTimeout(id);
  }

  setGamePriority(priority: GamePriority): Promise<void> {
    if (!inTauri) {
      mockPriority = priority;
      return Promise.resolve();
    }
    return invoke('set_game_priority', { priority });
  }

  setMemorySettings(settings: MemorySettings): Promise<void> {
    if (!inTauri) {
      mockMemorySettings = settings;
      return Promise.resolve();
    }
    return invoke('set_memory_settings', { settings });
  }

  /** Состояние памяти раз в несколько секунд; возвращает отписку. */
  async onMemory(fn: (s: MemoryStatus) => void): Promise<UnlistenFn> {
    if (inTauri) return listen<MemoryStatus>('memory', (e) => fn(e.payload));
    const id = setInterval(async () => fn(await this.memoryStatus()), 3000);
    return () => clearInterval(id);
  }

  /** Есть ли новая версия лаунчера (`?update` в браузере — показать пример). */
  updateCheck(): Promise<UpdateInfo | null> {
    if (inTauri) return invoke('update_check');
    return Promise.resolve(location.search.includes('update') ? { version: '0.2.0', current: '0.1.0', notes: null } : null);
  }

  updateInstall(): Promise<void> {
    return inTauri ? invoke('update_install') : new Promise((r) => setTimeout(r, 3000));
  }

  async onUpdateProgress(fn: (percent: number) => void): Promise<UnlistenFn> {
    if (inTauri) return listen<{ percent: number }>('update-progress', (e) => fn(e.payload.percent));
    return () => {};
  }

  openProfileFolder(): Promise<void> {
    return inTauri ? invoke('open_profile_folder') : Promise.resolve();
  }

  /** Выбрать папку игры; null — передумали. */
  async pickGameFolder(): Promise<string | null> {
    if (!inTauri) return 'D:\\Games\\Vintagestory';
    return invoke<string | null>('plugin:dialog|open', { options: { title: 'Папка, куда установлена Vintage Story', directory: true } });
  }

  setGamePath(path: string): Promise<GameInstall> {
    return inTauri ? invoke('set_game_path', { path }) : Promise.resolve({ path, version: '1.22.7' });
  }

  launcherInfo(): Promise<LauncherInfo> {
    return inTauri ? invoke('launcher_info') : Promise.resolve({ version: '0.1.0', profile: 'C:\\Users\\Игрок\\AppData\\Roaming\\LastHearth', tray: true });
  }

  setTray(enabled: boolean): Promise<void> {
    return inTauri ? invoke('set_tray', { enabled }) : Promise.resolve();
  }

  openModsFolder(): Promise<void> {
    return inTauri ? invoke('open_mods_folder') : Promise.resolve();
  }

  /** Известен ли пароль сервера и входили ли уже в Vintage Story. */
  gameReady(): Promise<{ password: boolean; vsLogin: boolean }> {
    return inTauri ? invoke('game_ready') : Promise.resolve({ password: mockPassword, vsLogin: true });
  }

  setServerPassword(password: string): Promise<void> {
    if (inTauri) return invoke('set_server_password', { password });
    mockPassword = true;
    return Promise.resolve();
  }

  launchGame(): Promise<void> {
    return inTauri ? invoke('launch_game') : Promise.resolve();
  }

  /** Сверяет и докачивает сборку; ход приходит в `onProgress`. Возвращает итоговый список модов. */
  async syncModpack(onProgress: (p: SyncProgress) => void): Promise<ModEntry[]> {
    if (inTauri) {
      const unlisten = await listen<SyncProgress>('sync-progress', (e) => onProgress(e.payload));
      try {
        return await invoke<ModEntry[]>('sync_modpack');
      } finally {
        unlisten();
      }
    }
    const steps = ['Качаем «Знаки»', 'Убираем старую версию «Знаков»', 'Сверяем файлы', 'Последняя проверка'];
    return new Promise((resolve) => {
      let p = 0;
      const id = setInterval(() => {
        p = Math.min(100, p + 3.5);
        onProgress({ percent: p, step: steps[Math.min(3, Math.floor(p / 26))], speedMbps: 18, done: p >= 100 });
        if (p >= 100) {
          clearInterval(id);
          mockMods = mockMods.filter((x) => x.state !== 'remove').map((x) => (x.state === 'update' ? { ...x, state: 'ok' as const } : x));
          resolve(mockOverview().mods);
        }
      }, 90);
    });
  }
}

/** Текст ошибки из ядра (Rust отдаёт строку). */
export function errorText(e: unknown): string {
  return typeof e === 'string' ? e : e instanceof Error ? e.message : 'Неизвестная ошибка';
}

const MB = 1024 * 1024;

let mockMemorySettings: MemorySettings = { auto: true, threshold: 80 };
let mockPriority: GamePriority = 'above';
let mockPassword = false;
let mockUser: User | null = null;
const mockSession: SessionStatus = {
  boost: { power: true, timer: true, cleanCache: true },
  powerActive: false, powerMissing: false, timer: 'works', timerMs: 15.6, cacheMb: 1340, lastCrash: null,
};
const MOCK_MEMORY: MemoryStatus = {
  totalMb: 16304, availMb: 5210, load: 68, gameRunning: false, deepAvailable: false,
  settings: mockMemorySettings, lastFreedMb: null, lastAgoS: null, lastAuto: false, priority: 'above',
};

const MOCK_SERVER: ServerInfo = {
  name: 'Last Hearth',
  address: 'play.lasthearth.ru',
  online: 43,
  maxPlayers: 80,
  pingMs: 38,
  season: '12 мая, 3 год, 14:30',
  gameVersion: '1.22.7',
};

/** Пример летописи для вёрстки в браузере */
const MOCK_CHRONICLE: Chronicle = {
  stale: false,
  error: null,
  events: [
    { id: 'e1', title: 'Зимняя ярмарка', text: 'Лавки на площади, состязание лучников и горячее вино у костра. Приходите всей дружиной.', art: null, location: 'Площадь', startsAt: '2026-12-21T16:00:00Z', endsAt: null, attendees: 12, url: 'https://lasthearth.ru/events' },
  ],
  news: [
    { id: 'n1', title: 'Сделка «По рукам» и ролевые имена', text: 'Подойдите к другому игроку и предложите сделку — у него появится приглашение с обратным отсчётом. Пока вы оба не согласитесь, вещи остаются у своих хозяев.', art: null, at: '2026-12-17T12:00:00Z', url: 'https://lasthearth.ru/news/n1' },
    { id: 'n2', title: 'Сады и розарий', text: 'Клумбы и розарии теперь занимают всю свою площадь, а рамка выделения показывает её как есть.', art: null, at: '2026-12-12T12:00:00Z', url: 'https://lasthearth.ru/news/n2' },
    { id: 'n3', title: 'Лавки больше не оставляют дыр', text: 'Прилавки снова видны всем, кто живёт рядом.', art: null, at: '2026-12-10T12:00:00Z', url: 'https://lasthearth.ru/news/n3' },
  ],
};

/** Пример для вёрстки в браузере (сами моды и описания — условные). */
let mockMods: ModEntry[] = (
  [
    ['Знаки', 'lhinsignia', '1.33.19', 4.1, 'update', 'required'],
    ['Ядро Last Hearth', 'lhcore', '0.4.8', 1.2, 'ok', 'required'],
    ['Правосудие', 'lhjustice', '0.9.4', 6.8, 'ok', 'required'],
    ['Арсенал', 'lharmory', '1.2.0', 18.3, 'ok', 'required'],
    ['Наряды', 'lhattire', '0.7.1', 22.6, 'ok', 'required'],
    ['Геральдика', 'lhheraldry', '0.5.2', 3.4, 'ok', 'required'],
    ['Осада', 'lhsiege', '0.3.0', 9.9, 'ok', 'required'],
    ['Vigor', 'vigor', '122.7.5', 0.4, 'ok', 'required'],
    ['Знаки (старая версия)', 'lhinsignia', '1.31.2', 4.0, 'remove', 'required'],
    ['OptiTime', 'optitime', '1.5.21', 0.3, 'ok', 'recommended', 'Больше кадров и меньше подтормаживаний'],
    ['Подсветка руды', 'oreglow', '1.4.0', 0.2, 'off', 'allowed', 'Жилы видно издалека — только с фонарём в руке'],
    ['Удобные подписи', 'betterlabels', '2.0.3', 0.1, 'off', 'allowed', 'Подписи на сундуках и ящиках крупнее и читаемее'],
    ['Миникарта', 'minimap', '2.1.0', 0.6, 'client', 'own'],
    ['Звуки шагов', 'footsteps', '0.9.2', 1.4, 'off', 'own'],
    ['Vigor', 'vigor', '122.6.0', 0.4, 'dup', 'own', 'Этот мод уже ставит сервер («Vigor»). Копию уберём в выключенные, чтобы игра не загрузила его дважды'],
  ] as [string, string, string, number, ModEntry['state'], ModEntry['kind'], string?][]
).map(([title, id, version, mb, state, kind, about]) => ({
  title, id, version, sizeBytes: Math.round(mb * MB), state, kind, about: about ?? null, file: `${id}_${version}.zip`,
}));

function mockOverview(): Overview {
  return { mods: mockMods.map((x) => ({ ...x })), error: null, notice: null, gameVersion: '1.22.7' };
}
