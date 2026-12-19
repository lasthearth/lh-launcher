import { ChangeDetectionStrategy, Component, inject, signal } from '@angular/core';

import type { GamePriority } from '../core/models';
import { SITE } from '../core/content';
import { Store, gb } from '../core/store';

/** Настройки: игра, память, ускорение и сам лаунчер. Хранятся в launcher.json профиля. */
@Component({
  selector: 'lh-settings',
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <div class="page">
      <div class="head"><div><h2>Настройки</h2><p>Игра, память, ускорение и сам лаунчер</p></div></div>
      <div class="body">
        <div class="opts">
          <div class="side">
            @for (s of sections; track s.id) {
              <button [class.on]="section() === s.id" (click)="jump(s.id)">{{ s.label }}</button>
            }
          </div>
          <div>
            <div class="grp" id="set-game">Игра</div>
            <div class="row">
              <div>
                <b>Папка Vintage Story</b>
                @if (store.game(); as g) { <span>Vintage Story {{ g.version ?? '' }} — можно указать другую папку</span> }
                @else { <span>Не нашли игру — укажите, куда она установлена</span> }
              </div>
              <button class="path" (click)="store.pickGamePath()" [attr.title]="store.game()?.path ?? null">
                <svg class="i" viewBox="0 0 16 16"><path d="M2 4.5h4l1.5 1.5H14v6.5H2z"/></svg><span class="pt">{{ store.game()?.path ?? 'Выбрать папку' }}</span>
              </button>
            </div>
            <div class="row">
              <div><b>Отдельный профиль</b><span>Моды и настройки сервера не смешиваются с вашей одиночной игрой</span></div>
              <button class="path" (click)="store.openProfileFolder()" [attr.title]="store.info()?.profile ?? null">
                <svg class="i" viewBox="0 0 16 16"><path d="M2 4.5h4l1.5 1.5H14v6.5H2z"/></svg><span class="pt">{{ store.info()?.profile ?? '%APPDATA%\\LastHearth' }}</span>
              </button>
            </div>
            @if (store.memory(); as m) {
              <div class="row">
                <div>
                  <b>Приоритет игры</b>
                  <span>{{ priorityHint[m.priority] }}</span>
                </div>
                <div class="seg" role="radiogroup" aria-label="Приоритет игры">
                  @for (p of priorities; track p.id) {
                    <button role="radio" [attr.aria-checked]="m.priority === p.id" [class.on]="m.priority === p.id"
                      (click)="store.setGamePriority(p.id)">{{ p.label }}</button>
                  }
                </div>
              </div>
            }
            <div class="grp" id="set-memory">Память во время игры</div>
            @if (store.memory(); as m) {
              <div class="row">
                <div>
                  <b>Освобождать память автоматически</b>
                  <span>Когда занято больше {{ m.settings.threshold }}%, лаунчер поджимает фоновые программы. Саму игру не трогает</span>
                </div>
                <button class="sw" [class.on]="m.settings.auto" (click)="store.setMemorySettings({ auto: !m.settings.auto })" aria-label="Освобождать память автоматически"></button>
              </div>
              <div class="row" [class.dim]="!m.settings.auto">
                <div><b>Когда начинать</b><span>Чем ниже порог, тем чаще лаунчер чистит память</span></div>
                <div class="mem">
                  <input type="range" min="60" max="95" step="5" [value]="m.settings.threshold" [disabled]="!m.settings.auto"
                    (change)="preview.set(null); store.setMemorySettings({ threshold: +$any($event.target).value })"
                    (input)="preview.set(+$any($event.target).value)"
                    [style.--p]="(((preview() ?? m.settings.threshold) - 60) / 35 * 100) + '%'">
                  <b>{{ preview() ?? m.settings.threshold }}%</b>
                </div>
              </div>
              <div class="row">
                <div>
                  <b>Сейчас занято {{ m.load }}%</b>
                  <span>
                    Свободно {{ gb(m.availMb) }} из {{ gb(m.totalMb) }}{{ m.gameRunning ? ' · игра запущена' : '' }}
                    @if (m.lastFreedMb !== null && m.lastAgoS !== null) { · {{ ago(m.lastAgoS) }} освободили {{ gb(m.lastFreedMb) }} }
                  </span>
                  <i class="bar"><i [style.width.%]="m.load" [class.hot]="m.load >= m.settings.threshold"></i></i>
                  @if (!m.deepAvailable) {
                    <span class="note">Кеш Windows лаунчер почистит, только если у него есть права администратора. Перезапустите его — Windows спросит разрешение</span>
                  }
                </div>
                <button class="btn" [disabled]="store.cleaning()" (click)="store.cleanMemory()">{{ store.cleaning() ? 'Чистим…' : 'Очистить' }}</button>
              </div>
            }
            @if (store.session(); as s) {
              <div class="grp" id="set-boost">Ускорение на время игры</div>
              <div class="row">
                <div>
                  <b>Высокая производительность</b>
                  <span>
                    @if (s.powerMissing) { На этом компьютере Windows не даёт включить такую схему питания }
                    @else { Пока идёт игра, Windows не экономит на процессоре. После игры вернём вашу схему питания }
                  </span>
                </div>
                <button class="sw" [class.on]="s.boost.power" (click)="store.setBoost({ power: !s.boost.power })" aria-label="Высокая производительность"></button>
              </div>
              <div class="row" [class.dim]="s.timer === 'unsupported'">
                <div>
                  <b>Точный таймер</b>
                  <span>
                    @switch (s.timer) {
                      @case ('works') { Кадры идут ровнее, меньше микрорывков. Сейчас шаг таймера {{ ms(s.timerMs) }} мс }
                      @case ('needsReboot') { Заработает после перезагрузки компьютера — так устроена Windows 11 }
                      @default { В вашей версии Windows 10 лаунчер не может ускорить таймер для игры }
                    }
                  </span>
                </div>
                <button class="sw" [class.on]="s.boost.timer" [disabled]="s.timer === 'unsupported'" (click)="store.setBoost({ timer: !s.boost.timer })" aria-label="Точный таймер"></button>
              </div>
              <div class="row">
                <div>
                  <b>Чистить кеш игры</b>
                  <span>Перед запуском, если моды поменялись или кеш вырос больше 2 ГБ. Сейчас он занимает {{ gb(s.cacheMb) }}</span>
                </div>
                <div class="pair">
                  <button class="btn" [disabled]="!s.cacheMb || store.memory()?.gameRunning" (click)="store.cleanGameCache()">Очистить сейчас</button>
                  <button class="sw" [class.on]="s.boost.cleanCache" (click)="store.setBoost({ cleanCache: !s.boost.cleanCache })" aria-label="Чистить кеш игры"></button>
                </div>
              </div>
              <div class="grp">Если что-то пошло не так</div>
              <div class="row">
                <div>
                  <b>Отчёт для администрации</b>
                  <span>Соберём логи игры, список модов и настройки в один файл. Пригодится, если игра вылетает или ведёт себя странно</span>
                </div>
                <button class="btn" [disabled]="store.reporting()" (click)="store.sendCrashReport()">{{ store.reporting() ? 'Собираем…' : 'Собрать отчёт' }}</button>
              </div>
            }
            <div class="grp" id="set-launcher">Лаунчер</div>
            @if (store.info(); as i) {
              <div class="row">
                <div><b>Прятать в трей на время игры</b><span>Лаунчер не мешает в Alt+Tab и вернётся сам, когда вы выйдете из игры</span></div>
                <button class="sw" [class.on]="i.tray" (click)="store.setTray(!i.tray)" aria-label="Прятать в трей на время игры"></button>
              </div>
              <div class="row">
                <div><b>Last Hearth Launcher {{ i.version }}</b><span>Сервер, летопись и правила — на сайте; вопросы и новости — в Discord</span></div>
                <div class="pair">
                  <button class="btn" (click)="store.openLink(site)">Сайт</button>
                  <button class="btn" (click)="store.openLink(discord)">Discord</button>
                </div>
              </div>
            }
          </div>
        </div>
      </div>
    </div>
  `,
  styles: `
    :host { position: absolute; inset: 0; }
    .opts { display: grid; grid-template-columns: 200px minmax(0, 1fr); gap: 48px; }
    .side { display: flex; flex-direction: column; gap: 2px; position: sticky; top: 0; align-self: start; }
    .side button { text-align: left; height: 38px; padding: 0 14px; border-radius: 8px; font: 600 13px/1 var(--sans); color: var(--ink-3); transition: background .4s, color .4s; }
    .side button:hover { color: var(--ink-2); }
    .side button.on { color: var(--ink); background: var(--raise-2); }
    .grp { font: 700 10px/1 var(--sans); letter-spacing: .16em; text-transform: uppercase; color: var(--ink-4); padding: 0 0 12px; }
    .grp + .row { border-top: 1px solid var(--line); }
    .row + .grp { padding-top: 28px; }
    .row { display: flex; align-items: center; justify-content: space-between; gap: 32px; padding: 16px 0; border-bottom: 1px solid var(--line); }
    .row > div > b { display: block; font: 600 14px/1.4 var(--sans); }
    .row > div > span { display: block; font: 400 12.5px/1.5 var(--sans); color: var(--ink-3); }
    .path { display: inline-flex; align-items: center; gap: 8px; height: 34px; padding: 0 12px; border-radius: 8px; background: var(--raise);
      box-shadow: inset 0 0 0 1px var(--line); font: 500 12px/1 ui-monospace, Consolas, monospace; color: var(--ink-2); white-space: nowrap; transition: box-shadow .4s; }
    .path .pt { max-width: 300px; overflow: hidden; text-overflow: ellipsis; }
    .path:hover { box-shadow: inset 0 0 0 1px #d6b57a55; }
    .mem { display: flex; align-items: center; gap: 16px; width: 280px; }
    .mem input { -webkit-appearance: none; appearance: none; flex: 1; height: 2px; border-radius: 2px; background: linear-gradient(90deg, var(--gold) var(--p), #ffffff1a var(--p)); }
    .mem input::-webkit-slider-thumb { -webkit-appearance: none; width: 14px; height: 14px; border-radius: 50%; background: #f1e7d4; box-shadow: 0 0 0 4px #d6b57a33; cursor: pointer; }
    .dim { opacity: .45; transition: opacity .4s; }
    .pair { display: flex; align-items: center; gap: 16px; flex: none; }
    .row .btn { white-space: nowrap; flex: none; }
    .row .btn:disabled, .row .sw:disabled { opacity: .45; pointer-events: none; }
    .seg { display: inline-flex; padding: 3px; gap: 2px; border-radius: 10px; background: var(--raise); box-shadow: inset 0 0 0 1px var(--line); flex: none; }
    .seg button { height: 30px; padding: 0 14px; border-radius: 7px; font: 600 12.5px/1 var(--sans); color: var(--ink-3); transition: background .4s, color .4s; }
    .seg button:hover { color: var(--ink-2); }
    .seg button.on { background: var(--raise-2); color: var(--ink); box-shadow: inset 0 0 0 1px #d6b57a33; }
    .bar { display: block; width: 280px; height: 2px; margin-top: 10px; border-radius: 2px; background: #ffffff14; overflow: hidden; }
    .bar > i { display: block; height: 100%; background: var(--gold); transition: width .8s var(--e), background .6s; }
    .bar > i.hot { background: var(--warn); }
    .note { display: block; margin-top: 8px; font: 400 12px/1.5 var(--sans); color: var(--ink-4); }
    .mem b { font: 600 13px/1 var(--sans); min-width: 44px; text-align: right; font-feature-settings: "tnum" 1; }
  `,
})
export class Settings {
  protected readonly store = inject(Store);
  protected readonly sections = [
    { id: 'set-game', label: 'Игра' },
    { id: 'set-memory', label: 'Память' },
    { id: 'set-boost', label: 'Ускорение' },
    { id: 'set-launcher', label: 'Лаунчер' },
  ];
  protected readonly section = signal('set-game');
  protected readonly site = SITE;
  protected readonly discord = 'https://discord.com/invite/FZb7SGrSFy';

  protected jump(id: string) {
    this.section.set(id);
    document.getElementById(id)?.scrollIntoView({ behavior: 'smooth', block: 'start' });
  }
  /** Значение порога, пока ползунок тянут */
  protected readonly preview = signal<number | null>(null);
  protected readonly gb = gb;

  protected ms(v: number): string {
    return (Math.round(v * 10) / 10).toString().replace('.', ',');
  }
  protected readonly priorities: { id: GamePriority; label: string }[] = [
    { id: 'normal', label: 'Обычный' },
    { id: 'above', label: 'Повышенный' },
    { id: 'high', label: 'Высокий' },
  ];
  protected readonly priorityHint: Record<GamePriority, string> = {
    normal: 'Игра получает процессор наравне с остальными программами',
    above: 'Фоновые программы меньше отнимают у игры кадры. Советуем',
    high: 'Ещё больше кадров, но на слабом ПК могут подтормаживать звук и мышь в других программах',
  };

  protected ago(s: number): string {
    if (s < 60) return 'только что';
    const m = Math.round(s / 60);
    return m < 60 ? `${m} мин назад` : `${Math.round(m / 60)} ч назад`;
  }
}
