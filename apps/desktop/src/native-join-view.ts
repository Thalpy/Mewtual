// The Chat V2 joiner's view of the start surface's join pane.
//
// Chat V2 joins differ from legacy joins in two ways the screen has to say plainly. A V2 invite
// carries no routes: the joiner types the founder's IP address, which the founder sends with the
// invite, and the join dials only that address. And `join_server` emits no `join-progress`
// steps for V2, so the legacy route diagram (`joinroutes.ts`) has nothing to draw. This module
// folds the few facts App.svelte does hold (is a review or a join in flight, did one fail, was
// the invite read) into the single route, phase and button that the shared start-surface
// markup renders. Pure, so the copy and the enablement rules are tested without a webview.
//
// Nothing here may claim more than App holds: there is no "connected" phase, because a
// successful join leaves the start surface entirely, and an error is shown as the backend
// worded it (App passes `errorText(failure)` through untouched).

export type NativeJoinInput = {
  /// The pasted invite, untrimmed.
  invite: string;
  /// The founder's IP address field, untrimmed.
  host: string;
  /// The joiner's display name, untrimmed. A V2 join refuses to send an empty one.
  displayName: string;
  /// `preview_invite` is in flight (App's `nativeInviteReview`).
  reviewing: boolean;
  /// `join_server` is in flight (App's `nativeJoinAttempt`).
  joining: boolean;
  /// Any other start-surface operation holds `busy` (a founding, or this join).
  busy: boolean;
  /// The invite was read and authenticated (App's `joinPreview`, V2 shape).
  reviewed: boolean;
  /// The last review or join failure, already worded for people; empty when none.
  error: string;
};

/// `data-phase` values the shared `.st-attempt-state` CSS styles.
export type NativeJoinPhase = "idle" | "dialling" | "failed";
export type NativeRouteState = "idle" | "active" | "failed";

export type NativeJoinView = {
  phase: NativeJoinPhase;
  /// The attempt panel's corner status, lower case to match the legacy panel.
  status: string;
  /// The one line drawn between YOU and THEM.
  route: { label: string; state: NativeRouteState };
  /// The failure panel's heading; empty unless `phase === "failed"`.
  headline: string;
  /// Whether the failure happened while reading the invite rather than while joining.
  failedOnInvite: boolean;
  button: { label: string; disabled: boolean };
};

export function nativeJoinView(input: NativeJoinInput): NativeJoinView {
  const invite = input.invite.trim();
  const ready = input.reviewed && !!input.host.trim() && !!input.displayName.trim();
  // The same rule the old V2 form used: one review at a time, and a reviewed invite joins only
  // once both the founder's address and your own name are filled in.
  const disabled = input.busy || input.reviewing || !invite || (input.reviewed && !ready);
  const label = input.joining
    ? "Joining…"
    : input.reviewing
      ? "Reviewing invite…"
      : input.reviewed
        ? "Join directly"
        : "Review invite";
  const button = { label, disabled };
  const direct = "direct to the founder's IP address";
  if (input.joining) {
    return { phase: "dialling", status: "joining", route: { label: direct, state: "active" }, headline: "", failedOnInvite: false, button };
  }
  if (input.reviewing) {
    return { phase: "dialling", status: "reading invite", route: { label: "checking the invite's signature", state: "active" }, headline: "", failedOnInvite: false, button };
  }
  if (input.error) {
    const failedOnInvite = !input.reviewed;
    return {
      phase: "failed",
      status: failedOnInvite ? "invite not read" : "not joined",
      route: { label: failedOnInvite ? "the invite" : direct, state: "failed" },
      headline: failedOnInvite ? "This invite could not be read" : "The join did not complete",
      failedOnInvite,
      button,
    };
  }
  if (input.reviewed) {
    return {
      phase: "idle",
      status: ready ? "ready to join" : "needs the founder's IP address",
      route: { label: direct, state: "idle" },
      headline: "",
      failedOnInvite: false,
      button,
    };
  }
  return {
    phase: "idle",
    status: "waiting for an invite",
    route: { label: invite ? "press Review invite" : "paste an invite and press Review", state: "idle" },
    headline: "",
    failedOnInvite: false,
    button,
  };
}
