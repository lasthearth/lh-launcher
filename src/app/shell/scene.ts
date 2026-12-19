import { ChangeDetectionStrategy, Component, DestroyRef, ElementRef, inject, viewChild, viewChildren, afterNextRender } from '@angular/core';

import { Frame } from '../core/frame';
import { Store } from '../core/store';

interface Mote { x: number; y: number; r: number; vx: number; vy: number; ph: number; hot: boolean; }

/** Фон: слайды избранного с цветокоррекцией, туман, пылинки, параллакс. */
@Component({
  selector: 'lh-scene',
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    @for (f of store.featured(); track $index; let i = $index) {
      <div #slide class="slide" [class.on]="store.featuredIndex() === i">
        <div class="ph" [style.background-image]="'url(&quot;' + f.art + '&quot;)'" [style.background-position]="f.artPosition ?? 'center'"></div>
      </div>
    }
    <div class="glow"></div>
    <div class="fog"></div>
    <div class="fog b"></div>
    <div class="shade"></div>
    <canvas #motes></canvas>
  `,
  styles: `
    :host { position: absolute; inset: 0; z-index: 0; overflow: clip; pointer-events: none; }
    .slide { position: absolute; inset: -30px; opacity: 0; transition: opacity 2.4s cubic-bezier(.45,0,.25,1); will-change: opacity, transform; }
    .slide.on { opacity: 1; }
    .ph { position: absolute; inset: 0; background-size: cover;
      filter: sepia(.5) saturate(.85) contrast(1.1) brightness(.58) hue-rotate(-10deg);
      transform: scale(1.12); transition: transform 16s cubic-bezier(.25,.1,.25,1); will-change: transform; }
    .slide.on .ph { transform: scale(1.02); }
    .glow { position: absolute; inset: 0; background: radial-gradient(80% 60% at 80% 10%, #ffb46a1f, transparent 60%); }
    .shade { position: absolute; inset: 0; background:
      linear-gradient(90deg, #080605 0, #080605e0 24%, #08060570 48%, transparent 68%),
      radial-gradient(38% 52% at 93% 58%, #080605cc, transparent 75%),
      linear-gradient(180deg, #08060599 0, transparent 22%, transparent 52%, #080605 92%),
      radial-gradient(130% 110% at 60% 40%, transparent 50%, #000000b0 100%); }
    .fog { position: absolute; left: -5%; right: calc(-800px - 5%); bottom: -8%; height: 44%; opacity: .4; will-change: transform;
      background: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='800' height='300'%3E%3Cfilter id='f'%3E%3CfeTurbulence type='fractalNoise' baseFrequency='.004 .012' numOctaves='4' seed='3'/%3E%3CfeColorMatrix values='0 0 0 0 .9 0 0 0 0 .75 0 0 0 0 .6 0 0 0 1.4 -.55'/%3E%3C/filter%3E%3Crect width='100%25' height='100%25' filter='url(%23f)'/%3E%3C/svg%3E") repeat-x 0 0 / 800px 100%;
      -webkit-mask: linear-gradient(0deg, #000 20%, transparent); mask: linear-gradient(0deg, #000 20%, transparent);
      animation: fog 80s linear infinite; }
    .fog.b { opacity: .25; animation-duration: 130s; animation-direction: reverse; bottom: -14%; }
    @keyframes fog { to { transform: translate3d(-800px, 0, 0); } }
    canvas { position: absolute; inset: 0; width: 100%; height: 100%; }
  `,
})
export class Scene {
  protected readonly store = inject(Store);
  private readonly frame = inject(Frame);
  private readonly slides = viewChildren<ElementRef<HTMLElement>>('slide');
  private readonly canvas = viewChild.required<ElementRef<HTMLCanvasElement>>('motes');

  constructor() {
    const destroy = inject(DestroyRef);
    afterNextRender(() => {
      const cv = this.canvas().nativeElement;
      const cx = cv.getContext('2d')!;
      const dpr = devicePixelRatio || 1;
      const W = (cv.width = cv.clientWidth * dpr);
      const H = (cv.height = cv.clientHeight * dpr);
      const spawn = (y?: number): Mote => ({
        x: Math.random() * W, y: y ?? Math.random() * H, r: (Math.random() + 0.3) * dpr,
        vx: (Math.random() - 0.5) * 6, vy: -(Math.random() * 10 + 2.5), ph: Math.random() * 6.3, hot: Math.random() < 0.15,
      });
      const motes = Array.from({ length: 70 }, () => spawn());

      const off = this.frame.add((_t, dt) => {
        const { x, y } = this.frame.pointer;
        const tr = `translate3d(${-x * 20}px, ${-y * 13}px, 0)`;
        for (const s of this.slides()) s.nativeElement.style.transform = tr;

        cx.clearRect(0, 0, W, H);
        for (const m of motes) {
          m.ph += dt * 0.6;
          m.x += (m.vx + Math.sin(m.ph) * 9) * dt * dpr;
          m.y += m.vy * dt * dpr;
          const a = (0.22 + 0.2 * Math.sin(m.ph * 2.3)) * (m.hot ? 1.5 : 1);
          cx.fillStyle = m.hot ? `rgba(255,150,70,${a})` : `rgba(255,232,196,${a * 0.6})`;
          cx.beginPath();
          cx.arc(m.x, m.y, m.r, 0, 7);
          cx.fill();
          if (m.y < -5) Object.assign(m, spawn(H + 5));
        }
      });
      destroy.onDestroy(off);
    });
  }
}
