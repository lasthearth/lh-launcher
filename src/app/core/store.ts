import { Injectable, computed, inject, signal } from '@angular/core';

import { Backend, errorText } from './backend';
import { featuredFrom, newsFrom } from './content';
import type { AuthStatus, Boost, Chronicle, LauncherInfo, UpdateInfo, Crash, GameInstall, GamePriority, MemorySettings, SessionStatus, MemoryStatus, ModEntry, Overview, Phase, ServerInfo, View } from './models';

const FEATURE_MS = 9000;

/** Состояние лаунчера на signals. */
@Injectable({ providedIn: 'root' })
export class Store {
  private readonly backend = inject(Backend);

  readonly view = signal<View>('home');
  readonly seenNews = signal(false);

  readonly server = signal<ServerInfo | null>(null);
  readonly mods = signal<ModEntry[]>([]);
  /** Почему сборку не удалось сверить (нет сети, не задан адрес…) */
  /** Сайт не ответил, сверились по сохранённому списку */
  readonly modsNotice = signal<string | null>(null);
  readonly modsError = signal<string | null>(null);
  readonly checking = signal(false);
  readonly game = signal<GameInstall | null | undefined>(undefined);

  readonly phase = signal<Phase>('idle');
  readonly progress = signal(100);
  readonly step = signal('');
  readonly speed = signal(0);

  readonly toast = signal<string | null>(null);

  readonly auth = signal<AuthStatus | null>(null);
  /** Ждём, пока игрок войдёт в браузере */
  readonly signingIn = signal(false);
  readonly memory = signal<MemoryStatus | null>(null);
  readonly session = signal<SessionStatus | null>(null);
  /** Последний вылет игры, пока игрок не отправил отчёт или не отмахнулся */
  readonly crash = signal<Crash | null>(null);
  readonly reporting = signal(false);
  readonly cleaning = signal(false);

  /** Летопись и события с сайта; null — ещё не загрузили */
  readonly chronicle = signal<Chronicle | null>(null);
  readonly featured = computed(() => featuredFrom(this.chronicle()));
  readonly news = computed(() => newsFrom(this.chronicle()));
  readonly featuredIndex = signal(0);
  private featureTimer = 0;

  readonly tally = computed(() => {
    const m = this.mods();
    const active = m.filter((x) => x.state === 'ok' || x.state === 'update' || x.state === 'client');
    return {
      count: m.filter((x) => x.kind === 'required' && x.state !== 'remove').length,
      sizeMb: Math.round(active.reduce((s, x) => s + x.sizeBytes, 0) / 1048576),
      updates: m.filter((x) => x.state === 'update').length,
      client: m.filter((x) => x.kind === 'own').length,
      extra: m.filter((x) => x.state === 'remove' || x.state === 'dup').length,
    };
  });

  async load() {
    // Онлайн и пинг приходят не сразу (до 8 с без сети) — не держим из-за них остальное
    this.refreshServer();
    this.refreshChronicle();
    setInterval(() => this.refreshServer(), 60_000);
    setInterval(() => this.refreshChronicle(), 10 * 60_000);
    const [game] = await Promise.all([this.backend.detectGame(), this.refreshMods()]);
    this.game.set(game);
    this.backend.memoryStatus().then((m) => this.memory.set(m), () => {});
    this.refreshSession();
    this.loadInfo();
    this.checkUpdate();
    setInterval(() => this.checkUpdate(), 6 * 3600_000);
    this.backend.authStatus().then((a) => this.auth.set(a), () => this.auth.set({ available: false, user: null }));
    this.backend.onCrash((c) => {
      this.crash.set(c);
      this.phase.set('idle');
      this.go('home');
    });
    this.backend.onMemory((m) => {
      const was = this.memory()?.gameRunning;
      this.memory.set(m);
      // Игру закрыли — кнопка снова «Играть»
      if (was && !m.gameRunning && this.phase() === 'live') this.phase.set('idle');
    });
    this.scheduleFeature(FEATURE_MS + 1500);
  }

  /** Проверить моды без изменений на диске. */
  async refreshMods(fresh = false): Promise<boolean> {
    this.checking.set(true);
    try {
      this.apply(await this.backend.modpack(fresh));
      return !this.modsError();
    } catch (e) {
      this.modsError.set(errorText(e));
      return false;
    } finally {
      this.checking.set(false);
    }
  }

  private apply(o: Overview) {
    this.mods.set(o.mods);
    this.modsError.set(o.error);
    this.modsNotice.set(o.notice);
  }

  /** Любое действие со списком модов: обновить список или показать, что пошло не так. */
  private async modsAction(run: () => Promise<Overview>, done?: string) {
    try {
      this.apply(await run());
      if (done) this.notify(done);
    } catch (e) {
      this.notify(errorText(e));
    }
  }

  setModEnabled(id: string, enabled: boolean) {
    return this.modsAction(() => this.backend.setModEnabled(id, enabled));
  }

  setOwnModEnabled(file: string, enabled: boolean) {
    return this.modsAction(() => this.backend.setOwnModEnabled(file, enabled));
  }

  removeOwnMod(m: ModEntry) {
    return this.modsAction(() => this.backend.removeOwnMod(m.file), `«${m.title}» в корзине — если что, его можно оттуда вернуть`);
  }

  async addOwnMods() {
    const paths = await this.backend.pickModFiles().catch((e) => (this.notify(errorText(e)), null));
    if (!paths?.length) return;
    const n = paths.length;
    await this.modsAction(() => this.backend.addOwnMods(paths), n === 1 ? 'Мод добавлен' : `Добавили модов: ${n}`);
  }

  async cleanMemory() {
    if (this.cleaning()) return;
    this.cleaning.set(true);
    try {
      const r = await this.backend.memoryClean();
      this.notify(r.freedMb >= 50 ? `Освободили ${gb(r.freedMb)}` : 'Памяти и так хватает');
      this.memory.set(await this.backend.memoryStatus());
    } catch (e) {
      this.notify(errorText(e));
    } finally {
      this.cleaning.set(false);
    }
  }

  async login() {
    if (this.signingIn()) return;
    this.signingIn.set(true);
    try {
      const user = await this.backend.authLogin();
      this.auth.set({ available: true, user });
      this.notify(`С возвращением, ${user.name}!`);
    } catch (e) {
      const msg = errorText(e);
      if (msg !== 'Вход отменён') this.notify(msg);
    } finally {
      this.signingIn.set(false);
    }
  }

  reopenLogin() {
    this.backend.authReopen().catch((e) => this.notify(errorText(e)));
  }

  async copyLoginLink() {
    try {
      const url = await this.backend.authLoginUrl();
      if (!url) return;
      await navigator.clipboard.writeText(url);
      this.notify('Ссылка на вход скопирована — вставьте её в адресную строку браузера');
    } catch {
      this.notify('Не получилось скопировать ссылку');
    }
  }

  cancelLogin() {
    this.backend.authCancel().catch(() => {});
  }

  async logout() {
    await this.backend.authLogout().catch(() => {});
    this.auth.update((a) => (a ? { ...a, user: null } : a));
    this.notify('Вы вышли из аккаунта');
  }

  async refreshSession() {
    try {
      const s = await this.backend.sessionStatus();
      this.session.set(s);
      if (s.lastCrash && !this.crash()) this.crash.set(s.lastCrash);
    } catch {
      /* не критично */
    }
  }

  async setBoost(patch: Partial<Boost>) {
    const cur = this.session();
    if (!cur) return;
    const boost = { ...cur.boost, ...patch };
    this.session.set({ ...cur, boost });
    try {
      this.session.set(await this.backend.setBoost(boost));
    } catch (e) {
      this.notify(errorText(e));
    }
  }

  async cleanGameCache() {
    try {
      const mb = await this.backend.cleanGameCache();
      this.notify(mb >= 1 ? `Кеш очищен — освободили ${gb(mb)}` : 'Кеш и так пуст');
      this.refreshSession();
    } catch (e) {
      this.notify(errorText(e));
    }
  }

  async sendCrashReport() {
    if (this.reporting()) return;
    this.reporting.set(true);
    try {
      const r = await this.backend.crashReport(true);
      this.crash.set(null);
      this.notify(r.sent ? 'Отчёт отправлен — спасибо, разберёмся' : 'Отчёт сохранили и открыли папку — пришлите файл администрации');
    } catch (e) {
      this.notify(errorText(e));
    } finally {
      this.reporting.set(false);
    }
  }

  dismissCrash() {
    this.crash.set(null);
    this.backend.dismissCrash().catch(() => {});
  }

  async setGamePriority(priority: GamePriority) {
    const cur = this.memory();
    if (cur) this.memory.set({ ...cur, priority });
    try {
      await this.backend.setGamePriority(priority);
    } catch (e) {
      this.notify(errorText(e));
    }
  }

  async setMemorySettings(patch: Partial<MemorySettings>) {
    const cur = this.memory();
    if (!cur) return;
    const settings = { ...cur.settings, ...patch };
    this.memory.set({ ...cur, settings });
    try {
      await this.backend.setMemorySettings(settings);
    } catch (e) {
      this.notify(errorText(e));
    }
  }

  go(v: View) {
    this.view.set(v);
    if (v === 'news') this.seenNews.set(true);
    if (v === 'settings') this.refreshSession();
  }

  async refreshServer() {
    try {
      this.server.set(await this.backend.serverInfo());
    } catch {
      /* прочерки остаются */
    }
  }

  async refreshChronicle() {
    try {
      const ch = await this.backend.chronicle();
      const before = this.chronicle()?.news[0]?.id;
      this.chronicle.set(ch);
      // Новая запись — точка на вкладке «Летопись»
      if (before && ch.news[0]?.id !== before) this.seenNews.set(false);
    } catch {
      /* остаётся то, что было */
    }
  }

  readonly info = signal<LauncherInfo | null>(null);
  /** Новая версия лаунчера, если вышла */
  readonly update = signal<UpdateInfo | null>(null);
  /** Ставим обновление: проценты загрузки (null — не ставим) */
  readonly updating = signal<number | null>(null);

  async checkUpdate() {
    try {
      this.update.set(await this.backend.updateCheck());
    } catch {
      /* без сети — в другой раз */
    }
  }

  async installUpdate() {
    if (this.updating() !== null) return;
    this.updating.set(0);
    const off = await this.backend.onUpdateProgress((p) => this.updating.set(Math.min(99, Math.round(p))));
    try {
      await this.backend.updateInstall(); // при успехе лаунчер перезапустится сам
    } catch (e) {
      this.notify(errorText(e));
    } finally {
      off();
      this.updating.set(null);
    }
  }

  async loadInfo() {
    try {
      this.info.set(await this.backend.launcherInfo());
    } catch {
      /* без сведений — блок просто не покажется */
    }
  }

  async pickGamePath() {
    const path = await this.backend.pickGameFolder();
    if (!path) return;
    try {
      const g = await this.backend.setGamePath(path);
      this.game.set(g);
      this.notify(`Нашли Vintage Story${g.version ? ' ' + g.version : ''}`);
    } catch (e) {
      this.notify(errorText(e));
    }
  }

  async setTray(enabled: boolean) {
    const was = this.info();
    if (was) this.info.set({ ...was, tray: enabled });
    try {
      await this.backend.setTray(enabled);
    } catch (e) {
      if (was) this.info.set(was);
      this.notify(errorText(e));
    }
  }

  openProfileFolder() {
    this.backend.openProfileFolder().catch((e) => this.notify(errorText(e)));
  }

  /** Страница сайта сервера в браузере. */
  openLink(url?: string) {
    if (!url) return;
    this.backend.openLink(url).catch((e) => this.notify(errorText(e)));
  }

  showFeature(i: number) {
    if (i === this.featuredIndex()) return;
    this.featuredIndex.set(i);
    this.scheduleFeature(FEATURE_MS);
  }

  private scheduleFeature(ms: number) {
    clearTimeout(this.featureTimer);
    this.featureTimer = setTimeout(
      () => this.showFeature((this.featuredIndex() + 1) % this.featured().length),
      ms,
    ) as unknown as number;
  }

  notify(text: string) {
    this.toast.set(text);
    setTimeout(() => this.toast() === text && this.toast.set(null), 2800);
  }

  /** Пароля сервера нигде нет — спрашиваем один раз перед запуском. */
  readonly askPassword = signal(false);

  async savePasswordAndPlay(pw: string) {
    try {
      await this.backend.setServerPassword(pw);
    } catch (e) {
      this.notify(errorText(e));
      return;
    }
    this.askPassword.set(false);
    await this.play();
  }

  async play() {
    const phase = this.phase();
    if (phase === 'live') {
      this.phase.set('idle');
      return;
    }
    if (phase !== 'idle') return;

    const ready = await this.backend.gameReady().catch(() => ({ password: true, vsLogin: true }));
    if (!ready.password) {
      this.askPassword.set(true);
      return;
    }
    this.askPassword.set(false);
    if (!ready.vsLogin) {
      this.notify('Игра один раз попросит войти в аккаунт Vintage Story — после входа нажмите «Играть» ещё раз');
    }

    this.phase.set('sync');
    this.progress.set(0);
    this.step.set('');
    try {
      const mods = await this.backend.syncModpack((p) => {
        this.progress.set(p.percent);
        this.step.set(p.step);
        this.speed.set(p.speedMbps);
      });
      this.mods.set(mods);
      this.modsError.set(null);
    } catch (e) {
      this.phase.set('idle');
      this.progress.set(100);
      this.modsError.set(errorText(e));
      this.notify(errorText(e));
      return;
    }
    await this.launch();
  }

  private async launch() {
    if (this.phase() !== 'sync') return;
    this.phase.set('launch');
    try {
      await this.backend.launchGame();
    } catch (e) {
      this.phase.set('idle');
      this.notify(errorText(e));
      return;
    }
    setTimeout(() => {
      this.phase.set('live');
      this.notify('Игра запускается — хорошей игры!');
    }, 1300);
  }
}

/** 1240 → «1,2 ГБ», 640 → «640 МБ» */
export function gb(mb: number): string {
  return mb >= 1000 ? `${(mb / 1024).toFixed(1).replace('.', ',')} ГБ` : `${Math.round(mb)} МБ`;
}
