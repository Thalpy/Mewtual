/** A pending admission comes from the native founder's entered removal
 * journal. A fresh roster observation cancels the previous timer. Reading
 * the same journal again must not cause an immediate retry loop. */
export class NativeRemovalRecovery {
  private lastAttempt: number | null = null;

  private readonly now: () => number;
  constructor(now = () => performance.now()) { this.now = now; }

  reset() { this.lastAttempt = null; }

  schedule(admission: string, current: () => boolean, resume: () => void) {
    if (!/^[0-9a-f]{64}$/.test(admission) || /^0+$/.test(admission)) return;
    const delay = this.lastAttempt === null ? 0 : Math.max(0, this.lastAttempt + 15000 - this.now());
    const timer = setTimeout(() => {
      if (!current()) return;
      this.lastAttempt = this.now();
      resume();
    }, delay);
    return () => clearTimeout(timer);
  }
}
