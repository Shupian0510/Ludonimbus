// 「收藏夹」 for one card or several chosen ones (docs/ui-design.md, section
// 3): ★收藏 and the user's own collections, like Steam's, each a switch that
// applies at once on every device (a tag on the game's card in the cloud,
// ludonimbus_core::shelf); a new one by its name. Each change is done when
// made, so a click beside the dialog closes it.
import { useState } from "react";
import { type Shelf } from "../api";
import { useT } from "../i18n";
import { Button, Icon, Modal, Toggle } from "./ui";

/** A collection's tag. */
export const colTag = (name: string): Shelf => `col:${name}`;

/** A name a collection can have: 1–40 characters, no line breaks, trimmed. */
export const colName = (raw: string): string | null => {
  const n = raw.trim();
  return n.length >= 1 && [...n].length <= 40 && !/[\u0000-\u001f]/.test(n) ? n : null;
};

/** Where the cards chosen stand on a shelf: all on it, some, none. */
type On = "all" | "some" | "none";

export function CollectionsDialog({
  title,
  favorite,
  collections,
  onSet,
  onClose,
}: {
  title: string;
  /** Where the cards stand on 「收藏」. */
  favorite: On;
  /** Every collection there is, with where the cards stand in it. */
  collections: Array<{ name: string; on: On }>;
  /** Put the cards on the shelf, or take them off. */
  onSet: (tag: Shelf, on: boolean) => Promise<void>;
  onClose: () => void;
}) {
  const t = useT();
  const c = t.collections;
  const [name, setName] = useState("");
  const valid = colName(name);
  const taken = !!valid && collections.some((x) => x.name === valid);

  const row = (label: React.ReactNode, on: On, tag: Shelf, icon: string) => (
    <label key={tag} className={`col-row${on === "some" ? " some" : ""}`}>
      <Icon name={icon} size={15} />
      <span className="col-name">{label}</span>
      {on === "some" && <span className="muted small">{c.some}</span>}
      <Toggle checked={on === "all"} onChange={(v) => void onSet(tag, v)} />
    </label>
  );

  const create = async () => {
    if (!valid || taken) return;
    await onSet(colTag(valid), true);
    setName("");
  };

  return (
    <Modal title={title} onClose={onClose} dismiss="light">
      <div className="col-list">
        {row(t.library.favorites, favorite, "favorite", "star")}
        {collections.map((x) => row(x.name, x.on, colTag(x.name), "bookmark"))}
      </div>
      <div className="col-new">
        <input
          className="input"
          value={name}
          maxLength={40}
          placeholder={c.newPlaceholder}
          onChange={(e) => setName(e.target.value)}
          onKeyDown={(e) => {
            if (e.key !== "Enter") return;
            e.preventDefault();
            void create();
          }}
          aria-label={c.newPlaceholder}
        />
        <Button small icon="plus" disabled={!valid || taken} onClick={create} title={taken ? c.taken : undefined}>
          {c.create}
        </Button>
      </div>
      {collections.length === 0 && <p className="muted small">{c.hint}</p>}
    </Modal>
  );
}
