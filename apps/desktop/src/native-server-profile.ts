/** Presentation belongs to one admitted device in one selected group. The native
 * command verifies the signed original before returning any of these fields. */
export type ServerProfile = {
  name: string; color: string; font: string; effect: string; description: string;
  bubble: string; avatar: string; banner: string;
};
export type MemberProfile = {
  admission: string; identity: string; signer: string; version: string; profile: ServerProfile;
};
type Subject = { admission: string; identity: string };

export function initialServerProfile(name: string): ServerProfile {
  return {name, color: "#4f8cff", font: "system", effect: "none", description: "", bubble: "", avatar: "", banner: ""};
}

/** Never attach a cached name by a short fingerprint, reused device, or display name. */
export function memberProfile(record: MemberProfile | undefined, member: Subject | undefined, signer?: string) {
  return member && record && member.admission === record.admission && member.identity === record.identity
    && /^[a-f0-9]{64}$/.test(record.signer) && (signer === undefined || signer === record.signer)
    ? record.profile : undefined;
}
