/** Private display preferences belong to one admission in one unlocked vault.
 * Numeric server IDs can be reused. Admission and retry records retain their original names. */
export type NativeLabelField = "server" | "personal";
export type NativeLocalLabels = Record<string, Partial<Record<NativeLabelField, string>>>;

const maxContexts = 256;
const contextPattern = /^[0-9a-f]{64}$/;

function validLabel(value: unknown): value is string {
  return typeof value === "string" && value.length > 0 && value.length <= 64
    && value === value.trim() && !/[\u0000-\u001f\u007f]/u.test(value);
}

/** Treat the optional presentation fields independently of critical chat retry data. */
export function readNativeLabels(value: unknown): NativeLocalLabels {
  const result: NativeLocalLabels = {};
  if (!value || typeof value !== "object" || Array.isArray(value)) return result;
  for (const [context, entry] of Object.entries(value).slice(0, maxContexts)) {
    if (!contextPattern.test(context) || !entry || typeof entry !== "object" || Array.isArray(entry)) continue;
    const { server, personal } = entry;
    if (validLabel(server) || validLabel(personal)) {
      result[context] = { ...(validLabel(server) && { server }), ...(validLabel(personal) && { personal }) };
    }
  }
  return result;
}

/** An empty label restores the admission name and frees the slot if both overrides are gone. */
export function changeNativeLabel(labels: NativeLocalLabels, context: string, field: NativeLabelField, input: string): NativeLocalLabels {
  const name = input.trim();
  if (!contextPattern.test(context) || (name && !validLabel(name))) throw Error("Use a single-line name of up to 64 characters.");
  if (name && !labels[context] && Object.keys(labels).length >= maxContexts) throw Error("This vault has reached its limit for custom names.");
  const next = { ...labels }, entry = { ...labels[context] };
  if (name) entry[field] = name;
  else delete entry[field];
  if (entry.server || entry.personal) next[context] = entry;
  else delete next[context];
  return next;
}
