import { ChangeDetectionStrategy, Component, ElementRef, afterRenderEffect, inject, signal, viewChildren } from '@angular/core';
import { getCurrentWindow } from '@tauri-apps/api/window';

import { inTauri } from '../core/backend';
import type { View } from '../core/models';
import { Store } from '../core/store';

const TABS: { id: View; label: string }[] = [
  { id: 'home', label: 'Очаг' },
  { id: 'news', label: 'Летопись' },
  { id: 'mods', label: 'Моды' },
  { id: 'settings', label: 'Настройки' },
];

/** Свой заголовок окна: марка, вкладки, игрок, кнопки окна. Пустое место тянет окно. */
@Component({
  selector: 'lh-titlebar',
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <div class="brand" data-tauri-drag-region><img src="art/logo.webp" alt="" width="26" height="26"><b>Last Hearth</b></div>
    <nav class="tabs"><div class="track">
      <span class="ind" #ind></span>
      @for (t of tabs; track t.id) {
        <button #tab class="tab" [class.on]="store.view() === t.id" (click)="store.go(t.id)">
          {{ t.label }}
          @if (t.id === 'news' && !store.seenNews()) { <span class="n"></span> }
        </button>
      }
    </div></nav>
    <div class="right">
      @if (store.update(); as up) {
        <button class="upd" [disabled]="store.updating() !== null" (click)="store.installUpdate()"
          [attr.title]="up.notes ?? 'Лаунчер скачает новую версию и перезапустится'">
          @if (store.updating() !== null) { Обновляем… {{ store.updating() }}% }
          @else { <i></i>Обновить до {{ up.version }} }
        </button>
      }
      @let a = store.auth();
      @if (a?.user; as u) {
        <div class="acct">
          <button class="who" (click)="menu.set(!menu())" [attr.aria-expanded]="menu()">
            <span class="av" [style.background-image]="u.avatar ? 'url(' + u.avatar + ')' : null"></span>
            <span><b>{{ u.name }}</b><small>{{ u.account }}</small></span>
          </button>
          @if (menu()) {
            <div class="menu" (mouseleave)="menu.set(false)">
              <button (click)="menu.set(false); store.logout()">Выйти из аккаунта</button>
            </div>
          }
        </div>
      } @else if (store.signingIn()) {
        <div class="wait">
          <span class="spin"></span><span>Войдите в браузере…</span>
          <button class="cancel" (click)="store.reopenLogin()" title="Браузер не открылся? Откроем страницу входа ещё раз">Открыть снова</button>
          <button class="cancel" (click)="store.copyLoginLink()" title="Скопировать ссылку и вставить в браузер самому">Скопировать ссылку</button>
          <button class="cancel" (click)="store.cancelLogin()">Отмена</button>
        </div>
      } @else if (a) {
        <button class="login" (click)="store.login()">
          <span class="av"></span><span><b>Войти</b><small>аккаунт Last Hearth</small></span>
        </button>
      }
      <div class="wc">
        <button aria-label="Свернуть" (click)="minimize()"><svg viewBox="0 0 12 12"><path d="M1 6h10"/></svg></button>
        <button class="x" aria-label="Закрыть" (click)="close()"><svg viewBox="0 0 12 12"><path d="M1.5 1.5l9 9M10.5 1.5l-9 9"/></svg></button>
      </div>
    </div>
  `,
  host: { 'data-tauri-drag-region': '' },
  styles: `
    :host { position: absolute; left: 0; right: 0; top: 0; height: 64px; z-index: 20; display: flex; align-items: center; padding: 0 16px 0 var(--gx); }
    .brand { display: flex; align-items: center; gap: 12px; }
    .upd { display: inline-flex; align-items: center; gap: 8px; height: 30px; padding: 0 14px; margin-right: 14px; border-radius: 20px;
      font: 600 12px/1 var(--sans); color: var(--gold); box-shadow: inset 0 0 0 1px #d6b57a55; background: #d6b57a0d; white-space: nowrap;
      font-feature-settings: "tnum" 1; transition: background .4s, box-shadow .4s; }
    .upd:hover:not(:disabled) { background: #d6b57a1f; box-shadow: inset 0 0 0 1px #d6b57a99; }
    .upd:disabled { cursor: default; }
    .upd i { width: 6px; height: 6px; border-radius: 50%; background: var(--gold); box-shadow: 0 0 8px var(--gold); }
    .brand img { width: 26px; height: 26px; object-fit: contain; pointer-events: none; }
    .brand b { font: 700 11.5px/1 var(--sans); letter-spacing: .24em; text-transform: uppercase; pointer-events: none; }
    /* вкладки — в общем ряду: справа может вырасти кнопка обновления и вход, наезжать не должны */
    .tabs { position: relative; flex: 1 1 auto; min-width: 0; display: flex; justify-content: center; margin: 0 24px; }
    .track { position: relative; display: flex; }
    .tab { position: relative; height: 64px; padding: 0 18px; font: 600 11.5px/1 var(--sans); letter-spacing: .16em; text-transform: uppercase; color: var(--ink-3); transition: color .5s var(--e); }
    .tab:hover { color: var(--ink-2); }
    .tab.on { color: var(--ink); }
    .n { position: absolute; top: 24px; right: 8px; width: 4px; height: 4px; border-radius: 50%; background: var(--ember); }
    .ind { position: absolute; left: 0; bottom: 16px; height: 1px; width: 0; background: var(--gold); transition: transform .8s var(--e), width .8s var(--e); pointer-events: none; }
    .ind.instant { transition: none; }
    .right { flex: none; display: flex; align-items: center; gap: 18px; }
    .who { display: flex; align-items: center; gap: 10px; padding: 6px 10px 6px 6px; border-radius: 10px; text-align: left; transition: background .4s; }
    .who:hover, .login:hover { background: var(--raise-2); }
    .login { display: flex; align-items: center; gap: 10px; padding: 6px 10px 6px 6px; border-radius: 10px; text-align: left; transition: background .4s; }
    .login b { display: block; font: 600 12.5px/1.2 var(--sans); color: var(--gold); }
    .login small { display: block; font: 500 11px/1.2 var(--sans); color: var(--ink-3); }
    .login .av { opacity: .5; }
    .acct { position: relative; }
    .menu { position: absolute; right: 0; top: calc(100% + 6px); min-width: 180px; padding: 4px; border-radius: 10px; background: #120d0bf2;
      box-shadow: inset 0 0 0 1px var(--line), 0 16px 40px #0009; z-index: 10; }
    .menu button { display: block; width: 100%; text-align: left; padding: 9px 12px; border-radius: 7px; font: 500 12.5px/1 var(--sans); color: var(--ink-2); }
    .menu button:hover { background: var(--raise-2); color: var(--ink); }
    .wait { display: flex; align-items: center; gap: 6px; white-space: nowrap; font: 500 12px/1 var(--sans); color: var(--ink-2); padding: 0 6px; }
    .spin { width: 14px; height: 14px; border-radius: 50%; border: 1.5px solid #ffffff22; border-top-color: var(--gold); animation: spin 1s linear infinite; }
    @keyframes spin { to { transform: rotate(360deg); } }
    .cancel { font: 600 11.5px/1 var(--sans); color: var(--ink-3); padding: 6px 8px; border-radius: 6px; }
    .cancel:hover { color: var(--ink); background: var(--raise-2); }
    .av { width: 28px; height: 28px; border-radius: 50%; background: url(/art/default-avatar.webp) center / cover; box-shadow: 0 0 0 1px var(--line-2); }
    .who b { display: block; font: 600 12.5px/1.2 var(--sans); }
    .who small { display: block; font: 500 11px/1.2 var(--sans); color: var(--ink-3); }
    .wc { display: flex; }
    .wc button { width: 36px; height: 30px; display: grid; place-items: center; color: var(--ink-3); border-radius: 6px; transition: background .3s, color .3s; }
    .wc button:hover { color: var(--ink); background: var(--raise-2); }
    .wc button.x:hover { background: #c2412d; color: #fff; }
    .wc svg { width: 10px; height: 10px; stroke: currentColor; stroke-width: 1.2; fill: none; }
  `,
})
export class Titlebar {
  protected readonly store = inject(Store);
  protected readonly menu = signal(false);
  protected readonly tabs = TABS;
  private readonly tabEls = viewChildren<ElementRef<HTMLElement>>('tab');
  private readonly indEl = viewChildren<ElementRef<HTMLElement>>('ind');
  private placed = false;

  constructor() {
    // Указатель под активной вкладкой; первый раз — без анимации, после загрузки шрифта.
    afterRenderEffect(() => {
      const i = TABS.findIndex((t) => t.id === this.store.view());
      const tab = this.tabEls()[i]?.nativeElement;
      const ind = this.indEl()[0]?.nativeElement;
      if (!tab || !ind) return;
      const place = () => {
        const w = tab.offsetWidth - 36;
        ind.style.width = `${w}px`;
        ind.style.transform = `translateX(${tab.offsetLeft + 18}px)`;
      };
      if (this.placed) return place();
      document.fonts.ready.then(() => {
        ind.classList.add('instant');
        place();
        ind.offsetWidth;
        ind.classList.remove('instant');
        this.placed = true;
      });
    });
  }

  minimize() {
    if (inTauri) getCurrentWindow().minimize();
  }

  close() {
    if (inTauri) getCurrentWindow().close();
  }
}
