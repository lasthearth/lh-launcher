import { ChangeDetectionStrategy, Component, afterNextRender, inject } from '@angular/core';
import { getCurrentWindow } from '@tauri-apps/api/window';

import { inTauri } from './core/backend';
import { Store } from './core/store';
import { Home } from './pages/home';
import { Mods } from './pages/mods';
import { News } from './pages/news';
import { Settings } from './pages/settings';
import { Scene } from './shell/scene';
import { Titlebar } from './shell/titlebar';

@Component({
  selector: 'app-root',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [Scene, Titlebar, Home, News, Mods, Settings],
  template: `
    <lh-scene />
    <div class="grain"></div>
    <lh-titlebar class="rise" />

    <section class="view" [class.on]="store.view() === 'home'"><lh-home /></section>
    <section class="view" [class.on]="store.view() === 'news'"><lh-news /></section>
    <section class="view" [class.on]="store.view() === 'mods'"><lh-mods /></section>
    <section class="view" [class.on]="store.view() === 'settings'"><lh-settings /></section>

    <div class="toast" [class.on]="!!store.toast()">{{ store.toast() }}</div>
  `,
  styles: `
    :host { display: block; position: relative; width: 100vw; height: 100vh; overflow: clip; isolation: isolate; background: var(--void); }
    .grain { position: absolute; inset: 0; z-index: 40; pointer-events: none; opacity: .05; mix-blend-mode: overlay;
      background: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='200' height='200'%3E%3Cfilter id='n'%3E%3CfeTurbulence type='fractalNoise' baseFrequency='.85' numOctaves='3' stitchTiles='stitch'/%3E%3C/filter%3E%3Crect width='100%25' height='100%25' filter='url(%23n)'/%3E%3C/svg%3E"); }
    .view { position: absolute; inset: 64px 0 0 0; z-index: 10; opacity: 0; visibility: hidden; transition: opacity .4s var(--ein), visibility 0s .4s; }
    .view.on { opacity: 1; visibility: visible; transition: opacity .9s var(--e) .1s; }
    .view ::ng-deep .head, .view ::ng-deep .body { transform: translateY(12px); opacity: 0; transition: transform .4s var(--ein), opacity .4s; }
    .view.on ::ng-deep .head { transform: none; opacity: 1; transition: transform 1.1s var(--e) .12s, opacity 1.1s var(--e) .12s; }
    .view.on ::ng-deep .body { transform: none; opacity: 1; transition: transform 1.2s var(--e) .24s, opacity 1.2s var(--e) .24s; }
    .toast { position: absolute; left: 50%; top: 76px; z-index: 50; display: flex; align-items: center; gap: 10px; transform: translate(-50%, -8px); opacity: 0; pointer-events: none;
      padding: 11px 16px; border-radius: 10px; background: #17110cf2; box-shadow: inset 0 0 0 1px var(--line-2), 0 20px 40px -16px #000; font: 600 12.5px/1 var(--sans); white-space: nowrap;
      transition: opacity .9s var(--e), transform 1s var(--e); }
    .toast::before { content: ""; width: 6px; height: 6px; border-radius: 50%; background: var(--gold); }
    .toast.on { opacity: 1; transform: translate(-50%, 0); }
  `,
})
export class App {
  protected readonly store = inject(Store);

  constructor() {
    this.store.load();
    // Окно создано скрытым: показываем после первой отрисовки, без белой вспышки.
    afterNextRender(() => {
      if (inTauri) getCurrentWindow().show();
    });
  }
}
