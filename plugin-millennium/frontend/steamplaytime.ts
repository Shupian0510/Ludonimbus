// Shows the playtime Ludonimbus recorded on all devices as Steam's own
// playtime of non-Steam shortcuts.
//
// Steam keeps a shortcut's minutes in two places, both MobX observables:
// - its app overview (`window.appStore.GetAppOverviewByAppID(id)`,
//   `minutes_playtime_forever`): the library hover, "sort by playtime" and
//   the grid's playtime sections;
// - its app details (`window.appDetailsStore.GetAppDetails(id)`,
//   `nPlaytimeForever`): the game page's 「游戏时间」 / "Play time". Steam
//   loads them only while something shows the game and replaces them each
//   time they change, so the open game page's details are followed through
//   the store's own listeners (`RegisterForAppData`) and set again at once.
//
// Only what Steam displays changes: Steam keeps counting on its own and
// nothing is written to its files. When Steam updates a value itself (after a
// session it counted, new details), that becomes its own value again; the
// higher of the two is shown, so time Ludonimbus didn't see is never hidden.
// Steam's values are put back when the plugin stops.

import { currentAccount, currentAppId } from './playbar';

const POLL_MS = 30_000;
/** How often the open game page is looked up (a string compare). */
const FOLLOW_MS = 1_000;

interface Total {
	appid: number;
	minutes: number;
}

/**
 * One of Steam's playtime fields shown differently: Steam's own latest value
 * and the value this plugin last set, per app id.
 */
export class Field {
	private readonly steam = new Map<number, number>();
	private readonly shown = new Map<number, number>();

	constructor(
		private readonly find: (appid: number) => Record<string, any> | null,
		private readonly key: string,
	) {}

	/** Show `minutes` (or Steam's own, when higher). Returns whether the app had the field to set. */
	show(appid: number, minutes: number): boolean {
		const o = this.lookup(appid);
		if (!o) return false;
		const current = Number(o[this.key] ?? 0);
		// Not what we set: Steam's own value (first time, or Steam updated it).
		if (this.shown.get(appid) !== current) this.steam.set(appid, current);
		const want = Math.max(minutes, this.steam.get(appid) ?? 0);
		if (current !== want) {
			try {
				o[this.key] = want;
			} catch {
				return false;
			}
		}
		this.shown.set(appid, want);
		return true;
	}

	/** Steam's own value again, where it still shows ours. */
	restore(appid: number): void {
		const o = this.lookup(appid);
		const own = this.steam.get(appid);
		if (o && own !== undefined && Number(o[this.key] ?? 0) === this.shown.get(appid)) {
			try {
				o[this.key] = own;
			} catch {
				/* leave it */
			}
		}
		this.shown.delete(appid);
		this.steam.delete(appid);
	}

	/** App ids this field shows a value of its own for. */
	ids(): number[] {
		return Array.from(this.shown.keys());
	}

	private lookup(appid: number): Record<string, any> | null {
		try {
			return this.find(appid) ?? null;
		} catch {
			return null;
		}
	}
}

export class SteamPlaytime {
	private timer: number | undefined;
	private followTimer: number | undefined;
	private stopped = false;
	/** Minutes over all devices, per app id, as last heard from Ludonimbus. */
	private totals = new Map<number, number>();
	private readonly overviews = new Field((id) => (window as any).appStore?.GetAppOverviewByAppID?.(id), 'minutes_playtime_forever');
	private readonly details = new Field((id) => (window as any).appDetailsStore?.GetAppDetails?.(id), 'nPlaytimeForever');
	/** The game page followed, and how to stop following it. */
	private following: { appid: number; unregister: () => void } | null = null;

	start(): void {
		this.stopped = false;
		this.tick();
		this.follow();
	}

	stop(): void {
		this.stopped = true;
		window.clearTimeout(this.timer);
		window.clearTimeout(this.followTimer);
		this.timer = this.followTimer = undefined;
		this.unfollow();
		for (const appid of this.overviews.ids()) this.overviews.restore(appid);
		for (const appid of this.details.ids()) this.details.restore(appid);
		this.totals.clear();
	}

	private async tick(): Promise<void> {
		try {
			// At most 10 s: a call that never returns must not stop the polling.
			const raw: unknown = await Promise.race([
				backend.get_playtimes(currentAccount()),
				new Promise((_, fail) => window.setTimeout(() => fail(new Error('timeout')), 10_000)),
			]);
			const v = (typeof raw === 'string' ? JSON.parse(raw) : raw) as { apps?: Total[] } | null;
			// Stopped while asking: leave Steam's values alone.
			if (this.stopped) return;
			// Ludonimbus not running: keep what is shown until it is back.
			if (v && Array.isArray(v.apps)) this.apply(v.apps);
		} catch {
			/* keep what is shown */
		}
		if (!this.stopped) this.timer = window.setTimeout(() => this.tick(), POLL_MS);
	}

	/** Exposed for tests. */
	apply(apps: Total[]): void {
		this.totals = new Map(apps.filter((a) => Number.isFinite(a.appid) && Number.isFinite(a.minutes)).map((a) => [a.appid, a.minutes]));
		for (const [appid, minutes] of this.totals) {
			this.overviews.show(appid, minutes);
			this.details.show(appid, minutes);
		}
		// No longer a Ludonimbus game (removed, unlinked): Steam's value again.
		for (const appid of this.overviews.ids()) if (!this.totals.has(appid)) this.overviews.restore(appid);
		for (const appid of this.details.ids()) if (!this.totals.has(appid)) this.details.restore(appid);
		this.follow();
	}

	/** Follow the open game page's details while it is a Ludonimbus game. */
	private follow(): void {
		window.clearTimeout(this.followTimer);
		this.followTimer = undefined;
		if (this.stopped) return;
		const id = Number(currentAppId());
		const appid = Number.isFinite(id) && this.totals.has(id) ? id : null;
		if (appid !== (this.following?.appid ?? null)) {
			this.unfollow();
			if (appid !== null) this.listen(appid);
		}
		this.followTimer = window.setTimeout(() => this.follow(), FOLLOW_MS);
	}

	private listen(appid: number): void {
		const store = (window as any).appDetailsStore;
		if (typeof store?.RegisterForAppData !== 'function') return;
		try {
			// Called at once with the details there are, and after each change
			// (Steam has just put its new details in place).
			const handle = store.RegisterForAppData(appid, () => {
				const minutes = this.totals.get(appid);
				if (minutes !== undefined && !this.stopped) this.details.show(appid, minutes);
			});
			this.following = { appid, unregister: () => handle?.unregister?.() };
		} catch {
			this.following = null;
		}
	}

	private unfollow(): void {
		try {
			this.following?.unregister();
		} catch {
			/* Steam dropped it already */
		}
		this.following = null;
	}
}
