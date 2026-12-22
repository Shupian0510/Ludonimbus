// The saves of a game in the cloud, shown in a Steam dialog when the
// Ludonimbus status item is clicked, in the app's words: "current", "kept",
// "make current". Making one current runs in the Ludonimbus app; the play bar
// follows its progress like any other sync.

import { ConfirmModal, DialogBody, DialogButton, DialogButtonPrimary, DialogFooter, DialogHeader, ModalRoot, showModal } from 'millennium';
import { useEffect, useState } from 'react';
import { bytes, currentAccount, dateTime, isGame, leavesNewer, parseReply, Snapshot, SnapshotList, StoreState, t } from './status';

/** The game the dialog is about. */
export interface VersionsOf {
	gameKey: string;
	appId: string;
	name: string;
	store: StoreState | null;
	/** Offer "hand to Ludonimbus" (backup only, and the app can do it through this plugin). */
	canTakeOver: boolean;
	/** Offer "sync now". */
	canSync: boolean;
}

const sleep = (ms: number) => new Promise((r) => window.setTimeout(r, ms));

type Load = { state: 'loading' } | { state: 'error'; message: string } | { state: 'ok'; list: SnapshotList };

function errorMessage(reply: unknown): string | null {
	const r = reply as { error?: string; status?: number; detail?: string | null };
	if (!r || !r.error) return null;
	if (r.status === 404 && !r.detail) return t().needUpdate;
	return r.detail ?? r.error;
}

function Row({
	s,
	list,
	notes,
	confirming,
	onRestore,
	onConfirm,
	onCancel,
}: {
	s: Snapshot;
	list: SnapshotList;
	/** What matters for writing it here, a sentence each. */
	notes: string[];
	confirming: boolean;
	onRestore: () => void;
	onConfirm: () => void;
	onCancel: () => void;
}) {
	const m = t();
	const isHead = s.id === list.headId;
	// The save whose content the saves here are (API 7): none when they changed since. An older app only knows the one synced last.
	const isCurrent = list.currentId !== undefined ? s.id === list.currentId : s.id === list.lastSyncedId;
	return (
		<div className="ludonimbus-version" data-current={isCurrent ? '1' : '0'}>
			<div className="ludonimbus-version-main">
				<div className="ludonimbus-version-title">
					<span>{dateTime(s.createdAt)}</span>
					<span className="ludonimbus-version-device">
						{s.deviceName}
						{s.deviceId === list.deviceId ? m.thisPc : ''}
					</span>
					{isHead && !isCurrent && <span className="ludonimbus-tag">{m.latest}</span>}
					{isCurrent && <span className="ludonimbus-tag ludonimbus-tag-blue">{m.current}</span>}
					{s.locked && <span className="ludonimbus-tag">{m.locked}</span>}
				</div>
				<div className="ludonimbus-version-sub">
					{m.trigger[s.trigger] ?? s.trigger} · {m.files(s.fileCount, bytes(s.totalSize))}
					{s.comment ? ` · “${s.comment}”` : ''}
				</div>
				{confirming && (
					<div className="ludonimbus-version-confirm">
						<div>
							<b>{m.restoreTitle}</b> {[m.restoreText(s.deviceName, dateTime(s.createdAt), list.line), ...notes].join(' ')}
						</div>
						<div className="ludonimbus-version-actions">
							<DialogButtonPrimary onClick={onConfirm}>{m.confirmRestore}</DialogButtonPrimary>
							<DialogButton onClick={onCancel}>{m.cancel}</DialogButton>
						</div>
					</div>
				)}
			</div>
			{!confirming && !isCurrent && (
				<DialogButton className="ludonimbus-version-restore" disabled={!!list.busy} onClick={onRestore}>
					{m.restore}
				</DialogButton>
			)}
		</div>
	);
}

function VersionsDialog({ of, win, closeModal, onStarted }: { of: VersionsOf; win: Window | null; closeModal?: () => void; onStarted: () => void }) {
	const { gameKey, name } = of;
	const m = t();
	const [load, setLoad] = useState<Load>({ state: 'loading' });
	const [confirm, setConfirm] = useState<string | null>(null);
	const [message, setMessage] = useState<string | null>(null);
	const [working, setWorking] = useState(false);
	const [store, setStore] = useState(of.store);
	const [canTakeOver, setCanTakeOver] = useState(of.canTakeOver);
	const [canSync, setCanSync] = useState(of.canSync);

	/**
	 * Hand the game to Ludonimbus: it runs in the app (the plugin turns Steam
	 * Cloud off when the app asks), and the dialog follows it to the end.
	 */
	const takeOver = async () => {
		setWorking(true);
		setMessage(m.takingOver);
		const err = errorMessage(parseReply(await backend.take_over(gameKey)));
		if (err) {
			setWorking(false);
			setMessage(m.cantTakeOver(err));
			return;
		}
		onStarted();
		for (let i = 0; i < 80; i++) {
			await sleep(1500);
			const s = parseReply(await backend.get_status(of.appId, currentAccount(), false));
			if (!isGame(s) || s.phase !== 'idle') continue;
			if (s.store === 'managed') {
				setStore('managed');
				setCanTakeOver(false);
				setCanSync(!leavesNewer(s));
				setMessage(m.takenOver);
			} else {
				setMessage(m.cantTakeOver(s.lastError ?? m.cantRead));
			}
			break;
		}
		setWorking(false);
	};

	/** Steam's own confirmation: this turns a protection off. */
	const askTakeOver = () => {
		showModal(
			<ConfirmModal
				strTitle={m.takeOverTitle}
				strDescription={m.takeOverText}
				strOKButtonText={m.takeOverDo}
				strCancelButtonText={m.cancel}
				onOK={() => void takeOver()}
			/>,
			win ?? window,
			{ strTitle: m.takeOverTitle, bNeverPopOut: true },
		);
	};

	useEffect(() => {
		backend
			.list_snapshots(gameKey)
			.then((raw) => {
				const reply = parseReply(raw);
				const err = errorMessage(reply);
				if (err) setLoad({ state: 'error', message: err });
				else setLoad({ state: 'ok', list: reply as unknown as SnapshotList });
			})
			.catch((e) => setLoad({ state: 'error', message: String(e) }));
	}, [gameKey]);

	const restore = async (id: string) => {
		setWorking(true);
		setMessage(m.restoring);
		const err = errorMessage(parseReply(await backend.restore(gameKey, id)));
		setWorking(false);
		if (err) {
			setMessage(m.cantRestore(err));
			setConfirm(null);
			return;
		}
		onStarted();
		closeModal?.();
	};

	const syncNow = async () => {
		const err = errorMessage(parseReply(await backend.sync_now(gameKey)));
		if (err) {
			setMessage(err);
			return;
		}
		onStarted();
		closeModal?.();
	};

	const list = load.state === 'ok' ? load.list : null;
	// An app before API 13 doesn't say it: Steam may ask of a game that is only backed up.
	const notes = list?.writeNotes ?? (store === 'backup' ? [m.restoreSteam] : []);
	return (
		<ModalRoot onCancel={closeModal} closeModal={closeModal} modalClassName="ludonimbus-versions-modal">
			<DialogHeader>{m.versionsTitle(list?.name ?? name)}</DialogHeader>
			<DialogBody>
				{load.state === 'loading' && <div className="ludonimbus-muted">{m.loadingVersions}</div>}
				{load.state === 'error' && <div className="ludonimbus-error">{load.message}</div>}
				{list && list.busy && <div className="ludonimbus-muted">{m.cantRestore(list.busy)}</div>}
				{list && list.snapshots.length === 0 && <div className="ludonimbus-muted">{m.noVersions}</div>}
				{list && list.snapshots.length > 0 && (
					<div className="ludonimbus-versions">
						{list.snapshots.map((s) => (
							<Row
								key={s.id}
								s={s}
								list={list}
								notes={notes}
								confirming={confirm === s.id}
								onRestore={() => setConfirm(s.id)}
								onConfirm={() => !working && restore(s.id)}
								onCancel={() => setConfirm(null)}
							/>
						))}
					</div>
				)}
				{message && <div className="ludonimbus-muted ludonimbus-message">{message}</div>}
			</DialogBody>
			<DialogFooter>
				<div className="ludonimbus-versions-footer">
					{canTakeOver && (
						<DialogButton onClick={askTakeOver} disabled={working || !!list?.busy}>
							{m.takeOver}
						</DialogButton>
					)}
					{canSync && (
						<DialogButton onClick={syncNow} disabled={!!list?.busy}>
							{m.syncNow}
						</DialogButton>
					)}
					<DialogButton
						onClick={() => {
							backend.open_game(gameKey);
							closeModal?.();
						}}
					>
						{m.openApp}
					</DialogButton>
					<DialogButtonPrimary onClick={closeModal}>{m.close}</DialogButtonPrimary>
				</div>
			</DialogFooter>
		</ModalRoot>
	);
}

/** Show the saves over the given Steam window. */
export function showVersions(win: Window | null, of: VersionsOf, onStarted: () => void): void {
	showModal(<VersionsDialog of={of} win={win} onStarted={onStarted} />, win ?? window, {
		strTitle: t().versionsTitle(of.name),
		bNeverPopOut: true,
	});
}
