import { Injectable } from '@angular/core';

export type FrameFn = (t: number, dt: number) => void;

/**
 * Один requestAnimationFrame на всё приложение: фон, пылинки, огонь, параллакс.
 * Работает вне обнаружения изменений (приложение без zone.js), а при скрытом
 * окне браузер сам приостанавливает кадры.
 */
@Injectable({ providedIn: 'root' })
export class Frame {
  private readonly subs = new Set<FrameFn>();
  private running = false;
  private last = 0;

  /** Сглаженное положение мыши в окне, от -0.5 до 0.5 по обеим осям. */
  readonly pointer = { x: 0, y: 0 };
  private target = { x: 0, y: 0 };

  constructor() {
    addEventListener('pointermove', (e) => {
      this.target.x = e.clientX / innerWidth - 0.5;
      this.target.y = e.clientY / innerHeight - 0.5;
    });
    document.addEventListener('pointerleave', () => (this.target = { x: 0, y: 0 }));
  }

  add(fn: FrameFn): () => void {
    this.subs.add(fn);
    if (!this.running) {
      this.running = true;
      this.last = performance.now();
      requestAnimationFrame(this.tick);
    }
    return () => this.subs.delete(fn);
  }

  private tick = (now: number) => {
    const dt = Math.min(0.05, (now - this.last) / 1000);
    this.last = now;
    const k = 1 - Math.pow(0.06, dt);
    this.pointer.x += (this.target.x - this.pointer.x) * k;
    this.pointer.y += (this.target.y - this.pointer.y) * k;
    for (const fn of this.subs) fn(now / 1000, dt);
    if (this.subs.size) requestAnimationFrame(this.tick);
    else this.running = false;
  };
}
