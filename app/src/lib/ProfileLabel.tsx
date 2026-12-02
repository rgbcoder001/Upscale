import { PROFILE_LABELS, type ProfileId } from "./api";

/**
 * A profile's name on its button. A narrow button may wrap before the bracketed part, never
 * inside it ("Real-CUGAN" must not split at its hyphen).
 */
export function ProfileLabel({ id }: { id: ProfileId }) {
  const label = PROFILE_LABELS[id];
  const at = label.indexOf(" (");
  if (at < 0) return <>{label}</>;
  return (
    <>
      {label.slice(0, at)} <span className="whitespace-nowrap">{label.slice(at + 1)}</span>
    </>
  );
}
