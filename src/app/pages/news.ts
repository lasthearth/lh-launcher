import { ChangeDetectionStrategy, Component, computed, inject } from '@angular/core';

import { SITE, dayTime } from '../core/content';
import { Store } from '../core/store';
import { plural } from '../core/text';

/** Летопись: записи с сайта сервера и ближайшие события. */
@Component({
  selector: 'lh-news',
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <div class="page">
      <div class="head">
        <div><h2>Летопись</h2><p>Что изменилось в мире — простыми словами</p></div>
        <div class="acts"><button class="btn" (click)="store.openLink(site + '/news')">Все записи на сайте</button></div>
      </div>
      <div class="body">
        @if (store.chronicle()?.error; as e) { <div class="note">{{ e }}</div> }
        @if (lead(); as l) {
          <div class="chron">
            <article class="lead" (click)="store.openLink(l.url)">
              <div class="art"><i [style.background-image]="'url(&quot;' + l.art + '&quot;)'"></i></div>
              <div class="kicker">{{ l.kicker }}</div>
              <h3>{{ l.title }}</h3>
              <p class="clamp3">{{ l.text }}</p>
            </article>
            <div class="entries">
              @for (n of rest(); track n.url) {
                <div class="entry" (click)="store.openLink(n.url)">
                  <div class="art"><i [style.background-image]="'url(&quot;' + n.art + '&quot;)'"></i></div>
                  <div><div class="kicker">{{ n.kicker }}</div><h4>{{ n.title }}</h4><p class="clamp2">{{ n.text }}</p></div>
                </div>
              }
            </div>
          </div>
        } @else if (store.chronicle()) {
          <div class="empty">В летописи пока пусто — загляните позже</div>
        } @else {
          <div class="empty">Загружаем летопись…</div>
        }

        @if (events().length) {
          <div class="grp"><h3>Скоро в мире</h3><button class="btn" (click)="store.openLink(site + '/events')">Все события</button></div>
          <div class="events">
            @for (e of events(); track e.id) {
              <div class="ev" (click)="store.openLink(e.url)">
                <div class="when">{{ when(e.startsAt) }}</div>
                <div class="what"><b>{{ e.title }}</b>@if (e.text) { <small class="clamp2">{{ e.text }}</small> }</div>
                <div class="meta">
                  @if (e.location) { <span>{{ e.location }}</span> }
                  @if (e.attendees) { <span>{{ people(e.attendees) }}</span> }
                </div>
              </div>
            }
          </div>
        }
      </div>
    </div>
  `,
  styles: `
    :host { position: absolute; inset: 0; }
    .chron { display: grid; grid-template-columns: minmax(0, 1.35fr) minmax(0, 1fr); gap: 40px; }
    .lead { cursor: pointer; }
    .lead .art { aspect-ratio: 16 / 9; }
    .lead:hover .art i, .entry:hover .art i { transform: scale(1.04); filter: sepia(.55) saturate(.8) hue-rotate(-10deg) contrast(1.1) brightness(.72); }
    .lead .kicker { margin-top: 20px; }
    .lead h3 { font: 600 21px/1.3 var(--sans); letter-spacing: -.015em; margin: 10px 0 8px; }
    .lead p { font: 400 14px/1.7 var(--sans); color: var(--ink-2); }
    .clamp3 { display: -webkit-box; -webkit-line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden; }
    .note { font: 500 12.5px/1.5 var(--sans); color: var(--ink-3); margin-bottom: 20px; }
    .empty { font: 500 13.5px/1.6 var(--sans); color: var(--ink-3); padding: 24px 0; }
    .grp { display: flex; align-items: center; justify-content: space-between; margin: 44px 0 14px; padding-bottom: 14px; border-bottom: 1px solid var(--line); }
    .grp h3 { font: 600 15px/1.3 var(--sans); letter-spacing: -.01em; }
    .events { display: flex; flex-direction: column; }
    .ev { display: grid; grid-template-columns: 150px minmax(0, 1fr) auto; gap: 24px; align-items: baseline; padding: 14px 0; border-bottom: 1px solid var(--line); cursor: pointer; }
    .ev .when { font: 600 13px/1.4 var(--sans); color: var(--gold); font-feature-settings: "tnum" 1; }
    .ev .what b { display: block; font: 600 14.5px/1.4 var(--sans); transition: color .4s; }
    .ev:hover .what b { color: var(--gold); }
    .ev .what small { font: 400 12.5px/1.6 var(--sans); color: var(--ink-3); margin-top: 2px; }
    .ev .meta { display: flex; gap: 14px; font: 500 12px/1.4 var(--sans); color: var(--ink-3); white-space: nowrap; }
    .entries { display: flex; flex-direction: column; }
    .entry { display: grid; grid-template-columns: 88px minmax(0, 1fr); gap: 18px; align-items: start; padding: 16px 0; border-bottom: 1px solid var(--line); cursor: pointer; }
    .entry:first-child { padding-top: 0; }
    .entry .art { aspect-ratio: 1; border-radius: 8px; }
    .entry h4 { font: 600 15px/1.35 var(--sans); letter-spacing: -.01em; margin: 7px 0 4px; transition: color .4s; }
    .entry:hover h4 { color: var(--gold); }
    .entry p { font: 400 12.5px/1.6 var(--sans); color: var(--ink-3); }
  `,
})
export class News {
  protected readonly store = inject(Store);
  protected readonly site = SITE;
  protected readonly lead = computed(() => this.store.news()[0] ?? null);
  protected readonly rest = computed(() => this.store.news().slice(1, 7));
  protected readonly events = computed(() => {
    const now = Date.now();
    return (this.store.chronicle()?.events ?? []).filter((e) => +new Date(e.endsAt ?? e.startsAt) + (e.endsAt ? 0 : 2 * 3600e3) > now).slice(0, 5);
  });

  protected when(iso: string) {
    return dayTime(iso);
  }

  protected people(n: number) {
    return plural(n, 'участник', 'участника', 'участников');
  }
}
