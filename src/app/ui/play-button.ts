import { ChangeDetectionStrategy, Component, DestroyRef, ElementRef, afterNextRender, computed, inject, input, output, viewChild } from '@angular/core';

import { Frame } from '../core/frame';
import type { Phase } from '../core/models';

/** Сила огня по состоянию: спокойно в покое, чуть ярче при сверке и запуске, гаснет в игре. */
const HEAT: Record<Phase, number> = { idle: 0.45, sync: 0.6, launch: 0.75, live: 0 };

interface Spark { x: number; y: number; vx: number; vy: number; l: number; }

@Component({
  selector: 'lh-play',
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <button [class.live]="phase() === 'live'" (click)="press.emit()">
      <canvas #fire></canvas>
      <span class="lab">{{ label() }}</span>
      <span class="sub">{{ sub() }}</span>
    </button>
  `,
  styles: `
    button { position: relative; width: 240px; height: 60px; border-radius: 10px; overflow: hidden; background: #170b04;
      box-shadow: inset 0 0 0 1px #e9c88a55, 0 12px 36px -18px #ff7a1f55; transition: box-shadow .8s var(--e), background .8s var(--e); }
    button:hover { box-shadow: inset 0 0 0 1px #f3d9a899, 0 12px 40px -18px #ff7a1f77; }
    button:active { opacity: .92; }
    button.live { background: #0f1509; box-shadow: inset 0 0 0 1px #9cc98266, 0 12px 40px -18px #9cc98244; }
    canvas { position: absolute; inset: 0; width: 100%; height: 100%; }
    .lab { position: relative; display: block; font: 700 14px/1 var(--sans); letter-spacing: .3em; padding-left: .3em; text-transform: uppercase; color: #fff3e2; }
    .sub { position: relative; display: block; margin-top: 6px; font: 600 10px/1 var(--sans); letter-spacing: .08em; color: #ffd8a6a6; }
  `,
})
export class PlayButton {
  readonly phase = input.required<Phase>();
  readonly realm = input('');
  readonly press = output<void>();

  protected readonly label = computed(() => ({ idle: 'Играть', sync: 'Готовим', launch: 'Запуск', live: 'В игре' })[this.phase()]);
  protected readonly sub = computed(() => ({
    idle: this.realm(),
    sync: 'Обновляем моды',
    launch: 'Ещё пара секунд',
    live: 'Нажмите, если уже вышли',
  })[this.phase()]);

  private readonly canvas = viewChild.required<ElementRef<HTMLCanvasElement>>('fire');
  private readonly frame = inject(Frame);

  constructor() {
    const destroy = inject(DestroyRef);
    afterNextRender(() => {
      const cv = this.canvas().nativeElement;
      const fx = cv.getContext('2d')!;
      const dpr = devicePixelRatio || 1;
      const W = (cv.width = cv.clientWidth * dpr);
      const H = (cv.height = cv.clientHeight * dpr);
      let heat = HEAT[this.phase()];
      let sparks: Spark[] = [];

      const off = this.frame.add((t, dt) => {
        heat += (HEAT[this.phase()] - heat) * (1 - Math.pow(0.5, dt));
        fx.globalCompositeOperation = 'source-over';
        fx.fillStyle = 'rgba(23,11,4,.3)';
        fx.fillRect(0, 0, W, H);
        if (heat > 0.02) {
          fx.globalCompositeOperation = 'lighter';
          for (let k = 0; k < 5; k++) {
            const x = W * (0.18 + k * 0.16) + Math.sin(t * 0.45 + k * 2) * W * 0.025;
            const r = Math.max(1, H * (0.75 + 0.1 * Math.sin(t * 0.6 + k * 1.3)) * heat * 1.6);
            const g = fx.createRadialGradient(x, H * 1.08, 0, x, H * 1.08, r);
            g.addColorStop(0, `rgba(255,180,90,${0.22 * heat})`);
            g.addColorStop(0.4, `rgba(255,110,25,${0.12 * heat})`);
            g.addColorStop(1, 'rgba(120,30,0,0)');
            fx.fillStyle = g;
            fx.fillRect(0, 0, W, H);
          }
          if (Math.random() < 2 * heat * dt) {
            sparks.push({ x: Math.random() * W, y: H, vx: (Math.random() - 0.5) * 9, vy: -(Math.random() * 21 + 15) * dpr, l: 0.7 });
          }
        }
        for (const s of sparks) {
          s.y += s.vy * dt;
          s.x += (s.vx + Math.sin(t * 1.5 + s.y * 0.03) * 7) * dt;
          s.l -= dt * 0.5;
          fx.fillStyle = `rgba(255,205,130,${s.l})`;
          fx.fillRect(s.x, s.y, 1.3 * dpr, 1.3 * dpr);
        }
        sparks = sparks.filter((s) => s.l > 0 && s.y > 0);
      });
      destroy.onDestroy(off);
    });
  }
}
