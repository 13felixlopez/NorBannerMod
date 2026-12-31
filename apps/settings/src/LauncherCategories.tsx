import { useState } from "react";
import type { Texts } from "./i18n";

type Props = {
  t: Texts;
  categories: Record<string, string[]>;
  onChange: (patch: Record<string, string[]>) => void;
};

/** Parses comma-separated app names or IDs into trimmed non-empty tokens. */
export function parseCategoryTokens(raw: string): string[] {
  return raw
    .split(",")
    .map((token) => token.trim())
    .filter((token) => token.length > 0);
}

/** Editor for `launcher.customCategories` (category name -> app tokens). */
export function LauncherCategories({ t, categories, onChange }: Props) {
  const [name, setName] = useState("");
  const [apps, setApps] = useState("");

  const entries = Object.entries(categories)
    .filter(([label, tokens]) => label.trim().length > 0 && tokens.length > 0)
    .sort(([a], [b]) => a.localeCompare(b));

  const add = () => {
    const label = name.trim();
    const tokens = parseCategoryTokens(apps);
    if (!label || tokens.length === 0) return;
    onChange({ [label]: tokens });
    setName("");
    setApps("");
  };

  const remove = (label: string) => {
    onChange({ [label]: [] });
  };

  return (
    <div className="launcher-categories">
      {entries.length === 0 ? (
        <p className="launcher-categories-empty">{t.launcherCustomCategoriesEmpty}</p>
      ) : (
        <ul className="launcher-categories-list">
          {entries.map(([label, tokens]) => (
            <li key={label} className="launcher-category-item">
              <div className="launcher-category-text">
                <strong>{label}</strong>
                <span>{tokens.join(", ")}</span>
              </div>
              <button type="button" className="text-link" onClick={() => remove(label)}>
                {t.launcherCategoryRemove}
              </button>
            </li>
          ))}
        </ul>
      )}
      <div className="launcher-category-form">
        <input
          type="text"
          value={name}
          placeholder={t.launcherCategoryNamePlaceholder}
          aria-label={t.launcherCategoryNamePlaceholder}
          maxLength={40}
          onChange={(e) => setName(e.target.value)}
        />
        <input
          type="text"
          value={apps}
          placeholder={t.launcherCategoryAppsPlaceholder}
          aria-label={t.launcherCategoryAppsPlaceholder}
          maxLength={240}
          onChange={(e) => setApps(e.target.value)}
          onKeyDown={(e) => { if (e.key === "Enter") add(); }}
        />
        <button
          type="button"
          className="tonal-button"
          disabled={!name.trim() || parseCategoryTokens(apps).length === 0}
          onClick={add}
        >
          {t.launcherCategoryAdd}
        </button>
      </div>
    </div>
  );
}
