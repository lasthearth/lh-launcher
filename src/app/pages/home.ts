import { ChangeDetectionStrategy, Component, DestroyRef, ElementRef, afterNextRender, computed, effect, inject, signal, untracked, viewChild } from '@angular/core';

import { Frame } from '../core/frame';
import { Store } from '../core/store';
import { plural } from '../core/text';
import { PlayButton } from '../ui/play-button';

/** Очаг: избранное, лента событий, панель запуска. */
@Component({
  selector: 'lh-home',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [PlayButton],
  template: `
    @let f = store.featured()[shown()] ?? store.featured()[0];
    <div class="hero" #hero [class.out]="out()">
      <div class="rise" style="animation-delay:.05s"><span class="line"><span class="kicker">{{ f.kicker }}</span></span></div>
      <h1 class="ttl rise" style="animation-delay:.12s">
        <span class="line" style="--d:.08s"><span>{{ f.title }}</span></span>
        <span class="line" style="--d:.16s"><span>{{ f.titleSecond }}</span></span>
      </h1>
      <p class="desc rise" style="animation-delay:.22s"><span class="line" style="--d:.26s"><span>{{ f.text }}</span></span></p>
      <button class="link rise" style="animation-delay:.3s" (click)="store.openLink(f.url)">{{ f.action }}<svg class="i" viewBox="0 0 16 16"><path d="M3 8h10M9 4l4 4-4 4"/></svg></button>
    </div>

    <div class="reel rise" style="animation-delay:.32s" [class.away]="store.crash() || store.askPassword()">
      @for (it of store.featured(); track $index; let i = $index) {
        <button class="ri" [class.on]="store.featuredIndex() === i" (click)="store.showFeature(i)">
          <span class="no">{{ (i + 1).toString().padStart(2, '0') }}</span>
          <span><b>{{ it.reelTitle }}</b><small>{{ it.reelMeta }}</small></span>
          <span class="bar">@if (store.featuredIndex() === i) { <i></i> }</span>
        </button>
      }
    </div>

    <div class="deck rise" style="animation-delay:.4s">
      @let s = store.server();
      <div class="realm">
        <span class="lbl">Мир</span>
        <button class="nm">{{ s?.name ?? '—' }}<svg class="i" viewBox="0 0 16 16"><path d="M4 6l4 4 4-4"/></svg></button>
        <span class="st">
          <span><span class="dot"></span><b>{{ s?.online ?? '—' }}</b> онлайн</span>
          <span><b>{{ s?.pingMs ?? '—' }}</b> мс</span>
          <span>{{ s?.season }}</span>
        </span>
      </div>
      <div class="vsep"></div>
      <div class="sync">
        <span class="lbl">Моды</span>
        <span class="t" [innerHTML]="syncTitle()"></span>
        <div class="track"><i #bar></i></div>
        <span class="s">{{ syncSub() }}</span>
      </div>
      <lh-play [phase]="store.phase()" [realm]="s?.name ?? ''" (press)="store.play()" />
    </div>

    @if (store.askPassword()) {
      <form class="crash pw" (submit)="$event.preventDefault(); store.savePasswordAndPlay(pw.value)">
        <b>Нужен пароль сервера</b>
        <p>Он есть на сайте: профиль → «Как играть». Введите его один раз — дальше лаунчер запомнит.</p>
        <input #pw type="password" autocomplete="off" spellcheck="false" placeholder="Пароль сервера" aria-label="Пароль сервера" />
        <div class="crash-acts">
          <button class="btn pri" type="submit">Сохранить и играть</button>
          <button class="btn" type="button" (click)="store.openLink('https://lasthearth.ru/profile/how-play')">Открыть сайт</button>
        </div>
      </form>
    } @else if (store.crash(); as c) {
      <div class="crash" role="alert">
        <b>Игра вылетела в {{ clock(c.at) }}</b>
        <p>Соберём логи и список модов в один файл — администрации так проще найти причину.</p>
        @if (c.reason) { <code>{{ c.reason }}</code> }
        <div class="crash-acts">
          <button class="btn pri" [disabled]="store.reporting()" (click)="store.sendCrashReport()">{{ store.reporting() ? 'Собираем…' : 'Отправить отчёт' }}</button>
          <button class="btn" (click)="store.dismissCrash()">Не нужно</button>
        </div>
      </div>
    }
  `,
  styles: `
    :host { position: absolute; inset: 0; }
    .hero { position: absolute; left: var(--gx); bottom: 186px; width: 520px; will-change: transform; }
    .ttl { font: 600 60px/1.04 var(--sans); letter-spacing: -.035em; margin: 18px 0; color: #f7ecd8; }
    .desc { font: 400 15px/1.7 var(--sans); color: var(--ink-2); max-width: 420px; }
    .link { margin-top: 24px; display: inline-flex; align-items: center; gap: 10px; font: 700 11px/1 var(--sans); letter-spacing: .16em; text-transform: uppercase;
      padding-bottom: 7px; box-shadow: inset 0 -1px 0 var(--line-2); transition: gap .6s var(--e), box-shadow .5s, color .5s, opacity 1.1s var(--e) .4s, transform 1.1s var(--e) .4s; }
    .link:hover { gap: 16px; box-shadow: inset 0 -1px 0 var(--gold); color: var(--gold); }
    .line { display: block; overflow: hidden; padding-bottom: .08em; margin-bottom: -.08em; }
    .line > span { display: inline-block; will-change: transform, opacity; transition: transform 1.3s var(--e) var(--d, 0s), opacity 1.3s var(--e) var(--d, 0s); }
    .out .line > span { transform: translateY(70%); opacity: 0; transition: transform .55s var(--ein), opacity .45s var(--ein); }
    .out .link { opacity: 0; transform: translateY(8px); transition: opacity .35s, transform .45s var(--ein); }

    .reel { position: absolute; right: var(--gx); bottom: 186px; width: 270px; }
    .ri { display: grid; grid-template-columns: 28px 1fr; width: 100%; padding: 13px 0; text-align: left; position: relative; opacity: .5; transition: opacity .8s var(--e); }
    .ri:hover { opacity: .8; }
    .ri.on { opacity: 1; }
    .no { font: 600 11px/1.6 var(--sans); color: var(--gold); font-feature-settings: "tnum" 1; }
    .ri b { display: block; font: 600 14px/1.35 var(--sans); }
    .ri small { display: block; font: 500 11.5px/1.4 var(--sans); color: var(--ink-3); margin-top: 2px; }
    .bar { position: absolute; left: 28px; right: 0; bottom: 0; height: 1px; background: var(--line); overflow: hidden; }
    .bar i { position: absolute; inset: 0; transform-origin: left; transform: scaleX(0); background: var(--gold); animation: fill 9s linear forwards; }
    @keyframes fill { to { transform: scaleX(1); } }

    .crash { position: absolute; right: var(--gx); bottom: 186px; width: 340px; padding: 18px 20px; border-radius: 12px;
      background: #120d0bee; box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--bad) 35%, transparent), 0 20px 50px #0008;
      animation: crashIn .8s var(--e) both; }
    .reel.away { visibility: hidden; }
    @keyframes crashIn { from { opacity: 0; transform: translateY(-8px); } }
    .crash b { display: block; font: 600 15px/1.3 var(--sans); color: var(--bad); }
    .crash p { margin: 6px 0 0; font: 400 13px/1.5 var(--sans); color: var(--ink-2); }
    .crash code { display: block; margin-top: 10px; font: 500 11.5px/1.45 ui-monospace, Consolas, monospace; color: var(--ink-3);
      overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
    .crash-acts { display: flex; gap: 8px; margin-top: 14px; }
    .pw { box-shadow: inset 0 0 0 1px #d6b57a44, 0 20px 50px #0008; }
    .pw b { color: var(--gold); }
    .pw input { display: block; width: 100%; box-sizing: border-box; margin-top: 12px; height: 38px; padding: 0 12px; border-radius: 8px; border: 0;
      background: #ffffff0d; box-shadow: inset 0 0 0 1px var(--line); color: var(--ink); font: 500 13.5px/1 var(--sans); outline: none; }
    .pw input:focus { box-shadow: inset 0 0 0 1px #d6b57a88; }
    .deck { position: absolute; left: var(--gx); right: var(--gx); bottom: 28px; height: 104px; display: flex; align-items: center; gap: 36px; border-top: 1px solid var(--line); }
    .realm { min-width: 220px; display: flex; flex-direction: column; gap: 6px; }
    .nm { display: flex; align-items: center; gap: 8px; font: 600 17px/1.2 var(--sans); letter-spacing: -.01em; width: max-content; }
    .nm svg { color: var(--ink-3); }
    .st { display: flex; gap: 14px; font: 500 12px/1 var(--sans); color: var(--ink-3); }
    .st > span { white-space: nowrap; }
    .st b { color: var(--ink-2); font-weight: 600; }
    .dot { display: inline-block; width: 6px; height: 6px; border-radius: 50%; background: var(--ok); margin-right: 7px; vertical-align: 1px; animation: pl 2.4s infinite; }
    @keyframes pl { 70% { box-shadow: 0 0 0 6px #9cc98200; } 0% { box-shadow: 0 0 0 0 #9cc98266; } }
    .vsep { width: 1px; height: 44px; background: var(--line); }
    .sync { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 8px; }
    .t { font: 600 13.5px/1.3 var(--sans); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
    .t ::ng-deep i { font-style: normal; color: var(--gold); }
    .s { font: 500 11.5px/1.2 var(--sans); color: var(--ink-3); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
    .track { height: 2px; border-radius: 2px; background: var(--line); position: relative; overflow: hidden; }
    .track i { position: absolute; left: 0; top: 0; bottom: 0; width: 100%; border-radius: 2px; background: linear-gradient(90deg, #d6b57a55, var(--gold)); }
  `,
})
export class Home {
  protected readonly store = inject(Store);

  protected clock(unix: number): string {
    return new Date(unix * 1000).toLocaleTimeString('ru-RU', { hour: '2-digit', minute: '2-digit' });
  }
  private readonly frame = inject(Frame);
  private readonly heroEl = viewChild.required<ElementRef<HTMLElement>>('hero');
  private readonly barEl = viewChild.required<ElementRef<HTMLElement>>('bar');

  /** Какой слайд показан текстом (меняется после того, как старый текст ушёл). */
  protected readonly shown = signal(0);
  protected readonly out = signal(false);

  protected readonly syncTitle = computed(() => {
    const t = this.store.tally();
    switch (this.store.phase()) {
      case 'sync': return `Готовим моды — <i>${Math.round(this.store.progress())}%</i>`;
      case 'launch': return 'Запускаем игру';
      case 'live': return `Вы на сервере <i>${this.store.server()?.name ?? ''}</i>`;
    }
    if (this.store.modsError()) return 'Не получилось сверить моды';
    if (t.updates) return `Перед игрой обновим <i>${plural(t.updates, 'мод', 'мода', 'модов')}</i>`;
    return `Всё готово — <i>${plural(t.count, 'мод', 'мода', 'модов')}</i> как на сервере`;
  });

  protected readonly syncSub = computed(() => {
    switch (this.store.phase()) {
      case 'sync': {
        const speed = this.store.speed();
        return speed >= 0.1 ? `${this.store.step()} · ${speed.toFixed(1).replace('.', ',')} МБ/с` : this.store.step();
      }
      case 'launch': return 'Ещё пара секунд';
      case 'live': return 'Лаунчер подождёт в трее';
      default: {
        const v = `Vintage Story ${this.store.game()?.version ?? this.store.server()?.gameVersion ?? ''}`;
        if (this.store.modsError()) return `${v} · подробности во вкладке «Моды»`;
        return this.store.modsNotice() ? `${v} · сайт не ответил, сверили по сохранённому списку` : `${v} · проверили только что`;
      }
    }
  });

  constructor() {
    let swap = 0;
    effect(() => {
      const i = this.store.featuredIndex();
      if (i === untracked(this.shown)) return;
      this.out.set(true);
      clearTimeout(swap);
      swap = setTimeout(() => {
        this.shown.set(i);
        requestAnimationFrame(() => requestAnimationFrame(() => this.out.set(false)));
      }, 650) as unknown as number;
    });

    const destroy = inject(DestroyRef);
    afterNextRender(() => {
      let prog = this.store.progress();
      const off = this.frame.add((_t, dt) => {
        const { x, y } = this.frame.pointer;
        this.heroEl().nativeElement.style.transform = `translate3d(${x * 7}px, ${y * 5}px, 0)`;
        prog += (this.store.progress() - prog) * (1 - Math.pow(0.0005, dt));
        this.barEl().nativeElement.style.width = `${prog.toFixed(2)}%`;
      });
      destroy.onDestroy(off);
    });
  }
}
