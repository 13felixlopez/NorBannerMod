import { VARIANTS, type Config, type Patch, type SpaceProfile } from "./config";
import { Select } from "./controls";
import type { Texts } from "./i18n";
import { parseCategoryTokens } from "./LauncherCategories";

type SpaceKey = "focus" | "gaming" | "study" | "chill";

type Props = {
  t: Texts;
  config: Config;
  change: (patch: Patch<Config>) => void;
};

const SPACE_KEYS: readonly SpaceKey[] = ["focus", "gaming", "study", "chill"];

function spaceLabel(t: Texts, key: SpaceKey): string {
  switch (key) {
    case "focus": return t.spaceFocus;
    case "gaming": return t.spaceGaming;
    case "study": return t.spaceStudy;
    case "chill": return t.spaceChill;
  }
}

/** Editor for `spaces.{focus,gaming,study,chill}` (variant, wallpaper, apps). */
export function SpaceProfiles({ t, config, change }: Props) {
  const variantOptions = [
    { value: "", label: t.spaceVariantDefault },
    ...VARIANTS.map((v, i) => ({ value: v, label: t.variantNames[i] ?? v })),
  ];

  const updateSpace = (key: SpaceKey, next: Partial<SpaceProfile>) => {
    change({ spaces: { [key]: next } });
  };

  return (
    <div className="space-profiles">
      {SPACE_KEYS.map((key) => {
        const profile = config.spaces?.[key] ?? {};
        const label = spaceLabel(t, key);
        return (
          <div key={key} className="space-profile-row">
            <div className="space-profile-header">
              <strong>{label}</strong>
              <Select
                label={`${label} — ${t.variant}`}
                value={profile.variant ?? ""}
                options={variantOptions}
                onChange={(variant) => updateSpace(key, { variant })}
              />
            </div>
            <div className="space-profile-inputs">
              <input
                type="text"
                value={profile.wallpaper ?? ""}
                placeholder={t.spaceWallpaperPlaceholder}
                aria-label={`${label} — ${t.spaceWallpaperPlaceholder}`}
                onChange={(e) => updateSpace(key, { wallpaper: e.target.value })}
              />
              <input
                type="text"
                value={(profile.apps ?? []).join(", ")}
                placeholder={t.spaceAppsPlaceholder}
                aria-label={`${label} — ${t.spaceAppsPlaceholder}`}
                onChange={(e) => updateSpace(key, { apps: parseCategoryTokens(e.target.value) })}
              />
            </div>
          </div>
        );
      })}
    </div>
  );
}
