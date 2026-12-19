import { ChangeDetectionStrategy, Component, computed, inject, signal } from '@angular/core';

import { Backend, errorText } from '../core/backend';
import type { ModEntry } from '../core/models';
import { Store } from '../core/store';
import { plural } from '../core/text';

/**
 * Моды: что требует сервер, что он разрешает поставить по желанию и ваши собственные.
 * Всё на одном экране, чтобы ничего не искать.
 */
@Component({
  selector: 'lh-mods',
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    @let t = store.tally();
    @let busy = store.phase() === 'sync';
    <div class="page">
      <div class="head">
        <div><h2>Моды</h2><p>Моды сервера лаунчер ставит и обновляет сам. Свои можно добавить и выключить в любой момент</p></div>
        <div class="acts">
          <button class="btn" (click)="openFolder()">Открыть папку</button>
          <button class="btn pri" [disabled]="store.checking() || busy" (click)="verify()">{{ store.checking() ? 'Проверяем…' : 'Проверить' }}</button>
        </div>
      </div>
      <div class="body">
        <div class="tally">
          <div><span class="lbl">Моды сервера</span><b>{{ t.count }}</b></div>
          <div><span class="lbl">Занимают</span><b>{{ t.sizeMb }}<small>МБ</small></b></div>
          <div><span class="lbl">Нужно обновить</span><b>{{ t.updates }}</b></div>
          <div><span class="lbl">Ваших</span><b>{{ t.client }}</b></div>
        </div>

        @if (store.modsError(); as err) {
          <div class="err"><b>Не получилось сверить моды с сервером</b><span>{{ err }}</span></div>
        } @else if (store.modsNotice(); as n) {
          <div class="soft">{{ n }}</div>
        }

        <section>
          <div class="grp"><div><h3>Нужны для игры на сервере</h3><p>Без них сервер не пустит. Обновятся сами перед запуском</p></div></div>
          @for (m of required(); track m.file) {
            <div class="row">
              <div class="nm"><b>{{ m.title }}</b>@if (m.about) { <small>{{ m.about }}</small> }</div>
              <span class="v">{{ m.version }}</span>
              <span class="z">{{ mb(m.sizeBytes) }}</span>
              <span class="ctl"><span class="state" [class]="m.state">{{ stateText(m) }}</span></span>
            </div>
          } @empty {
            <div class="empty">{{ store.modsError() ? 'Список появится, когда лаунчер достучится до сервера' : 'Загружаем список…' }}</div>
          }
        </section>

        <section>
          <div class="grp"><div><h3>Разрешены на сервере</h3><p>Ставить не обязательно. Включите, что нравится, — лаунчер скачает перед игрой</p></div></div>
          @for (m of catalog(); track m.file) {
            <div class="row">
              <div class="nm">
                <b>{{ m.title }}@if (m.kind === 'recommended') {<i class="tag">советуем</i>}</b>
                @if (m.about) { <small>{{ m.about }}</small> }
              </div>
              <span class="v">{{ m.version }}</span>
              <span class="z">{{ mb(m.sizeBytes) }}</span>
              <span class="ctl">
                <span class="state" [class]="m.state">{{ stateText(m) }}</span>
                <button class="sw" [class.on]="m.state !== 'off'" [disabled]="busy"
                  (click)="store.setModEnabled(m.id, m.state === 'off')" [attr.aria-label]="(m.state === 'off' ? 'Включить ' : 'Выключить ') + m.title"></button>
              </span>
            </div>
          } @empty {
            <div class="empty">Сервер пока ничего не разрешил дополнительно</div>
          }
        </section>

        <section>
          <div class="grp">
            <div><h3>Ваши моды</h3><p>Работают только у вас. Выключенный мод не удаляется — просто ждёт в папке ModsDisabled</p></div>
            <button class="btn" [disabled]="busy" (click)="store.addOwnMods()">
              <svg class="i" viewBox="0 0 16 16"><path d="M8 3v10M3 8h10"/></svg>Добавить мод
            </button>
          </div>
          @for (m of own(); track m.file) {
            <div class="row">
              <div class="nm">
                <b>{{ m.title }}@if (m.state === 'dup') {<i class="tag dup">копия</i>}</b>
                <small>{{ m.state === 'dup' ? m.about : m.file }}</small>
              </div>
              <span class="v">{{ m.version }}</span>
              <span class="z">{{ mb(m.sizeBytes) }}</span>
              <span class="ctl">
                <button class="del" [class.ask]="confirm() === m.file" [disabled]="busy" (click)="remove(m)"
                  [attr.aria-label]="'Удалить ' + m.title">
                  @if (confirm() === m.file) { Удалить? } @else {
                    <svg class="i" viewBox="0 0 16 16"><path d="M3 4.5h10M6.5 4.5V3h3v1.5M4.5 4.5l.6 8.5h5.8l.6-8.5"/></svg>
                  }
                </button>
                <button class="sw" [class.on]="m.state !== 'off'" [disabled]="busy"
                  (click)="store.setOwnModEnabled(m.file, m.state === 'off')" [attr.aria-label]="(m.state === 'off' ? 'Включить ' : 'Выключить ') + m.title"></button>
              </span>
            </div>
          } @empty {
            <div class="empty">Своих модов пока нет. Нажмите «Добавить мод» и выберите файл .zip — остальное лаунчер сделает сам</div>
          }
        </section>
      </div>
    </div>
  `,
  styles: `
    :host { position: absolute; inset: 0; }
    .err { display: grid; gap: 4px; padding: 14px 18px; margin-bottom: 24px; border: 1px solid color-mix(in srgb, var(--bad) 40%, transparent); border-radius: 10px; font: 500 13px/1.45 var(--sans); color: var(--ink-2); overflow-wrap: anywhere; }
    .err b { color: var(--bad); font-weight: 600; }
    .soft { padding: 12px 18px; margin-bottom: 24px; border-radius: 10px; background: var(--raise); box-shadow: inset 0 0 0 1px var(--line); font: 500 12.5px/1.5 var(--sans); color: var(--ink-3); }
    .tally { display: grid; grid-template-columns: repeat(4, 1fr); gap: 1px; background: var(--line); border-radius: 10px; overflow: hidden; margin-bottom: 32px; }
    .tally > div { background: #0b0907; padding: 16px 20px; }
    .tally b { display: block; font: 600 24px/1.2 var(--sans); letter-spacing: -.02em; margin-top: 8px; font-feature-settings: "tnum" 1; }
    .tally small { font: 500 13px/1 var(--sans); color: var(--ink-3); margin-left: 4px; }
    section + section { margin-top: 36px; }
    .grp { display: flex; align-items: flex-end; justify-content: space-between; gap: 24px; padding: 0 4px 12px; border-bottom: 1px solid var(--line); }
    .grp h3 { font: 600 15px/1.3 var(--sans); margin: 0; }
    .grp p { font: 400 12.5px/1.5 var(--sans); color: var(--ink-3); margin: 4px 0 0; }
    .grp .btn { flex: none; }
    .grp .btn .i { width: 14px; height: 14px; margin-right: 6px; }
    .row { display: grid; grid-template-columns: minmax(0, 1fr) 90px 80px 210px; align-items: center; column-gap: 24px;
      padding: 12px 4px; border-bottom: 1px solid var(--line); transition: background .4s; }
    .row:hover { background: var(--raise); }
    .row > :nth-child(n + 2) { text-align: right; }
    .nm { min-width: 0; }
    .nm b { display: flex; align-items: center; gap: 10px; font: 600 14px/1.3 var(--sans); }
    .nm small { display: block; margin-top: 2px; font: 400 12px/1.4 var(--sans); color: var(--ink-3); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
    .tag.dup { color: var(--ink-2); box-shadow: inset 0 0 0 1px #ffffff26; }
    .tag { font: 600 10.5px/1 var(--sans); font-style: normal; color: var(--gold); padding: 4px 7px; border-radius: 20px; box-shadow: inset 0 0 0 1px #d6b57a44; }
    .v, .z { font: 500 12.5px/1 var(--sans); color: var(--ink-2); font-feature-settings: "tnum" 1; }
    .z { color: var(--ink-3); }
    .ctl { display: flex; align-items: center; justify-content: flex-end; gap: 14px; }
    .state { font: 600 12px/1 var(--sans); display: inline-flex; align-items: center; gap: 8px; white-space: nowrap; }
    .state::before { content: ""; width: 6px; height: 6px; border-radius: 50%; background: currentColor; }
    .state.ok { color: var(--ok); }
    .state.update { color: var(--warn); }
    .state.remove { color: var(--bad); }
    .state.client { color: var(--ok); }
    .state.off { color: var(--ink-4); }
    .ctl .sw { flex: none; transform: scale(.8); transform-origin: right center; margin-left: -6px; }
    .del { display: inline-grid; place-items: center; height: 28px; min-width: 28px; padding: 0 6px; border-radius: 7px; color: var(--ink-4);
      font: 600 12px/1 var(--sans); transition: color .3s, background .3s; }
    .del .i { width: 15px; height: 15px; }
    .del:hover { color: var(--ink-2); background: var(--raise-2); }
    .del.ask { color: var(--bad); background: color-mix(in srgb, var(--bad) 12%, transparent); padding: 0 10px; }
    .empty { padding: 20px 4px; font: 400 13px/1.5 var(--sans); color: var(--ink-3); border-bottom: 1px solid var(--line); }
    button:disabled { opacity: .45; pointer-events: none; }
  `,
})
export class Mods {
  protected readonly store = inject(Store);
  private readonly backend = inject(Backend);

  protected readonly required = computed(() => this.store.mods().filter((m) => m.kind === 'required'));
  protected readonly catalog = computed(() =>
    this.store
      .mods()
      .filter((m) => m.kind === 'recommended' || m.kind === 'allowed')
      .sort((a, b) => (a.kind === b.kind ? a.title.localeCompare(b.title, 'ru') : a.kind === 'recommended' ? -1 : 1)),
  );
  protected readonly own = computed(() =>
    this.store
      .mods()
      .filter((m) => m.kind === 'own')
      .sort((a, b) => a.title.localeCompare(b.title, 'ru')),
  );

  /** Удаление — в два нажатия: первое спрашивает, второе убирает в корзину */
  protected readonly confirm = signal<string | null>(null);
  private confirmTimer = 0;

  protected stateText(m: ModEntry): string {
    switch (m.state) {
      case 'ok':
        return m.kind === 'required' ? 'На месте' : 'Включён';
      case 'update':
        return m.kind === 'required' ? 'Обновится' : 'Скачается';
      case 'remove':
        return 'Уберём';
      case 'client':
        return 'Включён';
      case 'off':
        return 'Выключен';
      case 'dup':
        return 'Уберём копию';
    }
  }

  protected remove(m: ModEntry) {
    clearTimeout(this.confirmTimer);
    if (this.confirm() !== m.file) {
      this.confirm.set(m.file);
      this.confirmTimer = setTimeout(() => this.confirm.set(null), 3000) as unknown as number;
      return;
    }
    this.confirm.set(null);
    this.store.removeOwnMod(m);
  }

  protected openFolder() {
    this.backend.openModsFolder().catch((e) => this.store.notify(errorText(e)));
  }

  protected async verify() {
    if (await this.store.refreshMods(true)) this.store.notify(this.verifyText());
  }

  protected verifyText() {
    const { updates, extra } = this.store.tally();
    if (!updates && !extra) return 'Всё сходится с сервером — можно играть';
    const parts = [];
    if (updates) parts.push(plural(updates, 'мод обновится', 'мода обновятся', 'модов обновятся'));
    if (extra) parts.push(plural(extra, 'старый мод уберём', 'старых мода уберём', 'старых модов уберём'));
    return `${parts.join(', ')} — сделаем это перед запуском`;
  }

  protected mb(b: number) {
    if (!b) return '—';
    return b < 1048576 ? `${Math.max(1, Math.round(b / 1024))} КБ` : `${(b / 1048576).toFixed(1).replace('.', ',')} МБ`;
  }
}
