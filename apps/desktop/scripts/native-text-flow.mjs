// Browser-only acceptance of the actual App route and its Native Text fixture.
// These are local-save/renderer claims; the Rust suite owns native authority.
export const nativeTextFlowExpression = String.raw`(async () => {
  const wait = async (predicate, label) => {
    const deadline = performance.now() + 12000;
    while (!predicate()) {
      if (performance.now() >= deadline) throw new Error('native text flow timed out: ' + label);
      await new Promise(resolve => setTimeout(resolve, 20));
    }
  };
  const input = (element, value) => {
    const prototype = element instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
    Object.getOwnPropertyDescriptor(prototype, 'value').set.call(element, value);
    element.dispatchEvent(new Event('input', { bubbles: true }));
  };
  if (new URLSearchParams(location.search).get('nativeText') === 'empty') {
    const entry = document.querySelector('[aria-label="Find or create a group"]');
    // V2 shares the wide tabbed start surface (contract change, Dec 2026). A V2 vault with no
    // groups opens on Found; the legacy-only folds (pairing, connection check) are absent.
    const localEntry = !!entry && entry.querySelector('#start-tab-found')?.getAttribute('aria-selected') === 'true'
      && !entry.querySelector('.st-secondary') && !entry.querySelector('.start-trust');
    const calls = [], base = window.__TAURI_INTERNALS__.invoke.bind(window.__TAURI_INTERNALS__);
    let holdMint = false, releaseMint, releaseFirstSelection, releaseFirstSend;
    const mintScopes = [];
    let holdFirstSelection = true, dispatched = 0;
    let firstSelectionAction, releaseViewportSelection, holdViewportSelection = true;
    let releaseThirdSend, secondNotice;
    const starts = [], selectionTurns = [];
    window.__TAURI_INTERNALS__.invoke = async (command, args, options) => {
      calls.push(command);
      if (command === 'mint_invite_fresh') {
        mintScopes.push([args.server, args.expectedContext]);
        if (mintScopes.length === 1) throw 'Invitations are busy. Retry the same request.';
      }
      if (command === 'send_message') dispatched++;
      if (command === 'get_message_page' && args.start !== undefined) starts.push(args.start);
      if (command === 'get_message_page' && args.ownAction) selectionTurns.push({ action: args.ownAction, dispatched });
      // An own receipt also probes the incoming store, where it has no copy.
      if (command === 'get_message_page' && args.receivedAction === secondNotice?.action && secondNotice) {
        return { backend: 'text-v2', scope: 'received-live', item: null };
      }
      const result = await base(command, args, options);
      if (command === 'send_message' && dispatched === 3) await new Promise(resolve => { releaseThirdSend = resolve; });
      if (command === 'get_message_page' && args.ownAction && dispatched === 2 && args.ownAction !== firstSelectionAction) {
        secondNotice = { server: args.server, channel: args.channel, context: args.expectedContext, action: args.ownAction };
      }
      if (command === 'send_message' && dispatched === 1) await new Promise(resolve => { releaseFirstSend = resolve; });
      if (command === 'get_message_page' && args.ownAction && dispatched === 1 && holdFirstSelection) {
        holdFirstSelection = false;
        firstSelectionAction = args.ownAction;
        await new Promise(resolve => { releaseFirstSelection = resolve; });
        return { ...result, scanning: true, item: null };
      }
      if (command === 'get_message_page' && args.ownAction === firstSelectionAction && dispatched === 2 && holdViewportSelection) {
        holdViewportSelection = false;
        await new Promise(resolve => { releaseViewportSelection = resolve; });
        return { ...result, scanning: true, item: null };
      }
      if (command === 'mint_invite_fresh' && holdMint) await new Promise(resolve => { releaseMint = resolve; });
      return result;
    };
    input(entry.querySelector('.st-me input'), 'Rowan');
    input(entry.querySelector('#start-panel-found input'), 'New local group');
    [...entry.querySelectorAll('button')].find(b => b.textContent.trim() === 'Create group').click();
    await wait(() => document.querySelector('.native-saved-chat'), 'created group selected');
    await wait(() => !document.querySelector('.native-saved-rows[aria-busy="true"]'), 'created history loaded');
    await wait(() => document.querySelector('#native-member-list h3')?.textContent.includes('(1)'), 'solo founder');
    const compose = document.querySelector('form[aria-label="Compose message"]');
    input(compose.querySelector('textarea'), 'Just me for now');
    const repeat = new KeyboardEvent('keydown', { key: 'Enter', repeat: true, bubbles: true, cancelable: true });
    compose.querySelector('textarea').dispatchEvent(repeat);
    if (!repeat.defaultPrevented || dispatched) throw new Error('held Enter may not edit or send a draft');
    compose.requestSubmit();
    await wait(() => releaseFirstSend && document.querySelector('.outgoing-echo .text')?.textContent === 'Just me for now', 'immediate echo before native acknowledgement');
    if (document.querySelector('.outgoing-echo .dtick')?.textContent !== '~' || document.querySelector('.outgoing-echo button')) throw new Error('provisional echo claims a receipt or has message actions');
    // Exercise a real Enter while native still owns the previous read. The
    // next, independent draft must remain editable through automatic dispatch.
    const field = compose.querySelector('textarea');
    input(field, 'One more');
    field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
    await wait(() => field.value === '', 'second message sealed during earlier read');
    if (dispatched !== 1) throw new Error('second native send overlapped the first read');
    await wait(() => document.querySelectorAll('.outgoing-echo').length === 2, 'two distinct provisional presses');
    input(field, 'Still typing');
    releaseFirstSend();
    await wait(() => releaseFirstSelection, 'first saved message is being selected');
    releaseFirstSelection();
    await wait(() => [...document.querySelectorAll('.own-message .text')].some(node => node.textContent === 'One more' && !node.closest('.outgoing-echo')), 'automatic second send');
    if (field.value !== 'Still typing' || dispatched !== 2 || starts.at(-1) !== '1') throw new Error('second send lost draft, duplicated dispatch, or reloaded history');
    if (selectionTurns.filter(turn => turn.action === firstSelectionAction && turn.dispatched === 1).length !== 1) throw new Error('a pending composer send did not get the next selection turn');
    // The first selection was interrupted by the second send. Now wait for
    // NativeSavedChat itself to resume that visible row via its real timer.
    // A third press must take the next turn without a manually invoked retry.
    await wait(() => releaseViewportSelection, 'viewport resumed the partial selection');
    input(field, 'One more while reading');
    field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
    await wait(() => field.value === '', 'third press sealed while the viewport reads');
    if (dispatched !== 2) throw new Error('third native send overlapped the viewport read');
    if (document.getElementById('native-message-' + firstSelectionAction)?.querySelector('.text,.msg-actions')) throw new Error('partial selection exposed an unselected body or controls');
    input(field, 'Still typing again');
    releaseViewportSelection();
    await wait(() => releaseThirdSend && secondNotice, 'third writer owns the lane');
    const turnsBeforeReceipt = selectionTurns.length;
    for (let n = 0; n < 2; n++) {
      await window.__TAURI_INTERNALS__.invoke('plugin:event|emit', { event: 'chat-v2-received', payload: secondNotice });
    }
    const secondBody = () => document.getElementById('native-message-' + secondNotice.action)?.querySelector('.text');
    // A receipt rereads the row but must not blank text that is on screen.
    const requireSecondBody = () => {
      if (secondBody()?.textContent !== 'One more') throw new Error('a receipt blanked a readable message');
    };
    requireSecondBody();
    if (selectionTurns.length !== turnsBeforeReceipt) throw new Error('a receipt competed with an active writer');
    releaseThirdSend();
    await wait(() => {
      requireSecondBody();
      return selectionTurns.slice(turnsBeforeReceipt).some(turn => turn.action === secondNotice.action);
    }, 'automatic receipt wake after the writer');
    const resumed = selectionTurns.slice(turnsBeforeReceipt);
    if (resumed[0]?.action === secondNotice.action || resumed.filter(turn => turn.action === secondNotice.action).length !== 1) {
      throw new Error('receipt debt was duplicated or ran before the saved Create selection');
    }
    await wait(() => [...document.querySelectorAll('.own-message:not(.outgoing-echo) .text')].some(node => node.textContent === 'One more while reading'), 'automatic third send');
    if (dispatched !== 3 || field.value !== 'Still typing again' ||
        selectionTurns.filter(turn => turn.action === firstSelectionAction && turn.dispatched === 2).length !== 1) throw new Error('viewport scan did not yield to the sealed press');
    input(field, '');
    await wait(() => document.getElementById('native-message-' + firstSelectionAction)?.querySelector('.text')?.textContent === 'Just me for now', 'solo send selected again');
    const soloMark = document.querySelector('.own-message .author .dtick');
    if (!soloMark?.title || soloMark.title !== soloMark.getAttribute('aria-label') ||
        soloMark.textContent !== '✓' || soloMark.classList.contains('d-all') ||
        document.querySelector('.own-message').textContent.includes(soloMark.title)) {
      throw new Error('solo message must show one inline tick with a local status on hover');
    }
    const wrench = document.querySelector('.server-head [aria-label="Server settings"]');
    const sidebar = document.querySelector('[aria-controls="native-member-list"]');
    if (sidebar.getAttribute('aria-expanded') === 'true') sidebar.click();
    const settings = () => document.querySelector('[role="dialog"][aria-label="Server settings"]');
    const button = name => [...(settings()?.querySelectorAll('button') ?? [])].find(b => b.textContent.trim() === name);
    const openInvites = async () => {
      wrench.click();
      await wait(() => button('Invites'), 'founder navigation with the sidebar closed');
      button('Invites').click();
    };
    const closeSettings = () => settings().querySelector('.stx-esc').click();
    await openInvites();
    const mint = () => button('Generate an invite');
    await wait(() => mint(), 'founder settings');
    mint().click();
    await wait(() => settings()?.querySelector('textarea.invite-code[readonly]')?.value === 'c5'.repeat(64), 'scoped invitation');
    if (mintScopes.length !== 2 || !mintScopes[0][1] || JSON.stringify(mintScopes[0]) !== JSON.stringify(mintScopes[1])) {
      throw new Error('busy invite must retry only the original group and context');
    }
    if (!button('Copy invite') || !button('Generate new invite')) throw new Error('revealed invite lacks its copy and regenerate actions');
    closeSettings();
    await wait(() => !settings(), 'closed settings before the sidebar shortcut');
    // The founder's sidebar shortcut opens the same page (the roster has confirmed founder).
    await wait(() => document.querySelector('.invite-quick'), 'founder invite shortcut');
    document.querySelector('.invite-quick').click();
    await wait(() => mint(), 'shortcut opens Invites');
    if (settings().querySelector('textarea.invite-code')) throw new Error('shortcut re-exposed the earlier invitation');
    closeSettings();
    await wait(() => !settings(), 'closed settings retire the invitation reveal');
    await openInvites();
    await wait(() => mint(), 'settings reopened');
    if (settings().querySelector('textarea.invite-code')) throw new Error('previous invitation exposed on reopening');
    holdMint = true;
    mint().click();
    await wait(() => releaseMint, 'second invitation reply held');
    closeSettings();
    await wait(() => !settings(), 'close while an invite is in flight');
    releaseMint();
    await openInvites();
    await wait(() => mint() && !mint().disabled, 'late invitation finished after close');
    if (settings().querySelector('textarea.invite-code')) throw new Error('late invitation exposed on a different settings visit');
    button('Members').click();
    await wait(() => settings()?.querySelector('.member-row')?.textContent.includes('Rowan (you)'), 'original roster in settings');
    button('Leave Server').click();
    await wait(() => button('Leave this server'), 'native Leave settings page');
    button('Leave this server').click();
    await wait(() => document.querySelector('[role=alertdialog] .danger-btn')?.textContent.trim() === 'Leave on this device', 'native leave confirmation');
    document.querySelector('[role=alertdialog] button[title=Stay]').click();
    if (sidebar.getAttribute('aria-expanded') !== 'false') throw new Error('settings changed the member sidebar preference');
    sidebar.click();
    await wait(() => document.querySelector('#native-member-list h3')?.textContent.includes('(1)'), 'restored solo roster');
    const toggle = document.querySelector('.orbit-btn');
    toggle.click();
    await wait(() => document.querySelector('.space-view'), 'Orbit opens for a native group');
    toggle.click();
    await wait(() => !document.querySelector('.space-view'), 'Orbit closes');
    const quietSolo = !document.querySelector('.error-toast,[aria-label="Chat diagnostics"]')
      && !document.querySelector('.native-saved-chat').textContent.includes('unavailable')
      && ![...document.querySelectorAll('#native-member-list button')].some(b => b.textContent === 'Chat history');
    return { localEntry, created: calls.includes('found_server'), ownHistory: calls.includes('get_message_page'),
      quietSolo, noLegacy: !calls.some(name => ['preview_invite','join_server','get_channels','get_members','get_online_members','durable_send_context'].includes(name)),
      noUnavailableControls: !document.querySelector('.dm-circle:enabled,.join-channel') };
  }
  await wait(() => document.querySelectorAll('.native-saved-rows > .own-message').length === 2
    && document.querySelector('.native-saved-rows').textContent.includes('A message recovered after reconnecting.'), 'own and automatically recovered messages');
  const firstTick = '#native-message-' + 'b1'.repeat(32) + ' .dtick.d-all';
  await wait(() => document.querySelector(firstTick)?.title === 'The other member replied to this message.',
    'a signed reply and the current roster produce the inline blue double tick');
  const root = document.querySelector('.native-saved-chat');
  const localScope = [...root.querySelectorAll('.native-saved-rows > .own-message')]
    .every(row => row.querySelector('.author strong')?.textContent === 'Rowan');
  const calls = [], base = window.__TAURI_INTERNALS__.invoke.bind(window.__TAURI_INTERNALS__);
  const pendingAdmission = 'b4'.repeat(32);
  let confirmedAction;
  let allowRemoval = false, pendingRemoval = false, settledRemoval = false;
  let releaseManual, releaseRemoval;
  window.__TAURI_INTERNALS__.invoke = async (command, args, options) => {
    calls.push({command,args});
    if (command === 'get_message_page' && args.ownAction && args.ownAction === confirmedAction
        && args.presentation === 'confirmed-copies') {
      const page = await base(command, args, options);
      return { ...page, item: { ...page.item, holders: [pendingAdmission] } };
    }
    if (command === 'get_native_chat_members' && pendingRemoval) {
      return { members: [], canRemove: false, pendingRemoval: pendingAdmission };
    }
    if (command === 'get_native_chat_members' && (allowRemoval || settledRemoval)) {
      const roster = await base(command,args,options);
      return { ...roster, canRemove: allowRemoval,
        members: roster.members.filter(member => !settledRemoval || member.admission !== pendingAdmission) };
    }
    if (command === 'remove_native_chat_member') {
      if (allowRemoval && args.expectedAdmission === pendingAdmission && !('resumeOnly' in args)) {
        await new Promise(resolve => { releaseManual = resolve; });
        pendingRemoval = true; allowRemoval = false;
        throw new Error('The removal was saved. Refresh the member list to confirm.');
      }
      if (!pendingRemoval || args.expectedAdmission !== pendingAdmission || args.resumeOnly !== true) throw new Error('unexpected removal retry');
      await new Promise(resolve => { releaseRemoval = resolve; });
      pendingRemoval = false; settledRemoval = true;
      return null;
    }
    return base(command,args,options);
  };
  if (document.querySelector('.server-icon.add:enabled') ||
      !root.querySelector('input[type=file]') || !root.querySelector('[title="Emoji"]') ||
      !root.querySelector('[aria-label="Insert a link or embed"]')) throw new Error('V2 composer or group controls regressed');
  document.body.dispatchEvent(new KeyboardEvent('keydown',{key:'f',ctrlKey:true,bubbles:true,cancelable:true}));
  await wait(() => root.querySelector('.native-find input'), 'V2 search opens');
  input(root.querySelector('.native-find input'), 'recovered after reconnecting');
  await wait(() => root.querySelector('.search-current')?.textContent.includes('recovered after reconnecting'), 'V2 search selects a received row');
  root.querySelector('.search-current [aria-label="Pin for this view"]').click();
  document.querySelector('[aria-label="Pinned messages"]').click();
  await wait(() => root.querySelector('.native-find small')?.textContent.includes('1 / 1'), 'view pin');
  root.querySelector('[aria-label="Close search"]').click();
  if (calls.some(call => call.command === 'get_messages')) throw new Error('V2 search requested legacy history');
  const composer = root.querySelector('textarea'); input(composer, 'Browser Native Text save');
  root.querySelector('form').dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
  await wait(() => [...root.querySelectorAll('.own-message:not(.outgoing-echo)')].some(row => row.textContent.includes('Browser Native Text save')), 'new original rendered');
  const send = calls.find(call => call.command === 'send_message');
  const newMark = () => document.getElementById('native-message-' + send.args.retryToken)?.querySelector('.dtick');
  await wait(() => calls.some(call => call.args?.ownAction === send.args.retryToken) && newMark(), 'selected own revision');
  if (newMark().classList.contains('d-all')) throw new Error('a local save cannot confirm a silent recipient');
  confirmedAction = send.args.retryToken;
  await base('plugin:event|emit', { event: 'chat-v2-received', payload: {
    server: send.args.server, context: send.args.expectedContext, channel: send.args.channel, action: confirmedAction,
  } });
  await wait(() => newMark()?.classList.contains('d-all')
    && newMark()?.title === 'The other member returned a verified copy of this revision.',
    'a background receipt updates the visible message without a reload');
  const sendIndex = calls.findIndex(call => call === send);
  const sealedFirst = sendIndex >= 0 && calls.slice(0, sendIndex).some(call => {
    if (call.command !== 'save_ui_state') return false;
    try {
      const intent = JSON.parse(call.args.json).nativeTextIntents?.[send.args.retryToken];
      return intent?.kind === 'create' && intent.token === send.args.retryToken && intent.server === send.args.server
        && intent.channel === send.args.channel && intent.expectedContext === send.args.expectedContext && intent.text === send.args.text;
    } catch { return false; }
  });
  const members = document.querySelector('button[aria-controls="native-member-list"]');
  if (members.getAttribute('aria-expanded') === 'false') members.click();
  const namedButton = (scope, label) => [...(scope?.querySelectorAll('button') ?? [])]
    .find(button => button.textContent.trim() === label);
  const memberList = () => document.querySelector('#native-member-list');
  document.querySelector('.server-head [aria-label="Server settings"]').click();
  const settings = () => document.querySelector('[role="dialog"][aria-label="Server settings"]');
  await wait(() => settings()?.querySelector('input[type=checkbox]'), 'debug preference');
  settings().querySelector('input[type=checkbox]').click();
  settings().querySelector('.stx-esc').click();
  await wait(() => namedButton(memberList(), 'Chat history'), 'owner audit entry');
  namedButton(memberList(), 'Create my contact code').click();
  await wait(() => memberList().querySelector('input[readonly]')?.value === 'c4'.repeat(242), 'founder contact code');
  const shared = calls.find(call => call.command === 'share_native_chat_contact');
  const founderContact = Object.keys(shared.args).length === 2 && shared.args.server === send.args.server
    && shared.args.expectedContext === send.args.expectedContext
    && !namedButton(memberList(), 'Connect');
  namedButton(memberList(), 'Chat history').click();
  const audit = () => document.querySelector('dialog[open][aria-labelledby="native-audit-title"]');
  await wait(() => namedButton(audit(), 'View changes'), 'saved history index');
  namedButton(audit(), 'View changes').click();
  await wait(() => audit()?.textContent.includes('A retained edit from the same device.'), 'saved revision');
  const ownerAudit = audit().textContent.includes('Signed record details')
    && calls.filter(call => call.command === 'get_message_page' && 'auditAction' in call.args).length === 2;
  namedButton(audit(), 'Held posts').click();
  await wait(() => audit()?.textContent.includes('A late post held for review.'), 'held post audit');
  const heldAudit = calls.some(call => call.command === 'get_message_page'
    && call.args.heldAfter === null && call.args.limit === 2)
    && audit().textContent.includes('Awaiting review')
    && !audit().textContent.includes('A retained edit from the same device.');
  const check = namedButton(audit(), 'Check device for posts');
  const noCheckOnOpen = check.disabled && !calls.some(call => call.command === 'check_native_chat_removed_posts');
  const removed = audit().querySelector('select');
  removed.value = 'dd'.repeat(32);
  removed.dispatchEvent(new Event('change', { bubbles: true }));
  input(audit().querySelector('input'), 'c2'.repeat(242));
  await wait(() => !check.disabled, 'explicit holder check ready');
  check.click();
  await wait(() => audit().textContent.includes('Device check finished.')
    && audit().textContent.includes('Awaiting review'), 'connected holder check and refreshed list');
  const checkCall = calls.find(call => call.command === 'check_native_chat_removed_posts');
  const heldCheck = noCheckOnOpen && Object.keys(checkCall.args).length === 4
    && checkCall.args.server === send.args.server && checkCall.args.expectedContext === send.args.expectedContext
    && checkCall.args.expectedAdmission === 'dd'.repeat(32) && checkCall.args.contact === 'c2'.repeat(242)
    && audit().textContent.includes('Awaiting review')
    && audit().querySelector('input').value === '';
  namedButton(audit(), 'Reject').click();
  await wait(() => namedButton(audit(), 'Reopen'), 'rejected decision displayed');
  const decision = calls.find(call => call.command === 'decide_native_chat_held_post');
  const decisionControl = !!decision && Object.keys(decision.args).length === 11 && decision.args.choice === 'reject'
    && calls.slice(0, calls.indexOf(decision)).some(call => {
      if (call.command !== 'save_ui_state') return false;
      const intents = Object.values(JSON.parse(call.args.json).nativeTextIntents ?? {});
      return intents.some(intent => intent.kind === 'review' && intent.choice === 'reject'
        && intent.caseId === decision.args.caseId && intent.token.slice(32) === decision.args.intent);
    });
  namedButton(audit(), 'Close').click();
  const notice = { event: 'chat-v2-membership', payload: { server: send.args.server, context: send.args.expectedContext, removed: false } };
  allowRemoval = true;
  await base('plugin:event|emit', notice);
  await wait(() => namedButton(memberList(), 'Remove'), 'confirmed removal available');
  namedButton(memberList(), 'Remove').click();
  await wait(() => namedButton(memberList(), 'Confirm removal'), 'confirm selected member');
  namedButton(memberList(), 'Confirm removal').click();
  await wait(() => releaseManual, 'removal submitted');
  members.click();
  await wait(() => !memberList(), 'members closed');
  releaseManual();
  await wait(() => releaseRemoval, 'automatic recovery with Members closed');
  await base('plugin:event|emit', notice);
  members.click();
  await wait(() => memberList()?.textContent.includes('Updating members'), 'pending roster');
  const onlyPendingRemoval = !memberList().textContent.includes('Members (0)')
    && !namedButton(memberList(), 'Remove') && !namedButton(memberList(), 'Chat history') && !namedButton(memberList(), 'Finish member removal');
  releaseRemoval();
  await wait(() => namedButton(memberList(), 'Chat history'), 'selected roster after retry');
  const retry = calls.find(call => call.command === 'remove_native_chat_member' && call.args.resumeOnly)?.args;
  const pendingRemovalControl = onlyPendingRemoval && retry?.server === send.args.server
    && retry.expectedContext === send.args.expectedContext && retry.expectedAdmission === pendingAdmission && retry.resumeOnly === true
    && calls.filter(call => call.command === 'remove_native_chat_member').length === 2
    && !document.body.innerText.includes('Refresh the member list to confirm');
  const form = document.querySelector('form[aria-label="Compose message"]');
  const scroller = () => document.querySelector('.native-saved-rows');
  const messageId = 'native-message-' + 'd3'.repeat(32);
  await wait(() => form.getAttribute('aria-busy') === 'false', 'composer ready after roster update');
  input(form.querySelector('textarea'), Array(50).fill('Long newer message').join('\n'));
  form.requestSubmit();
  const longRow = () => [...document.querySelectorAll('.own-message:not(.outgoing-echo)')].find(row => row.querySelector('.text')?.textContent.startsWith('Long newer message'));
  await wait(() => longRow(), 'longer conversation');
  scroller().scrollTop = scroller().scrollHeight;
  await wait(() => document.getElementById(messageId).getBoundingClientRect().bottom <= scroller().getBoundingClientRect().top, 'old reply offscreen');
  document.querySelector('.inbox-circle').click();
  await wait(() => document.querySelector('.inbox-screen .reply-tag'), 'native Inbox finds an authorized reply');
  const preview = document.querySelector('.inbox-screen .inbox-text').textContent;
  if (preview.includes('surprise ending') || !preview.includes('〔Hidden text〕')) throw new Error('Inbox exposed a spoiler');
  document.querySelector('.inbox-screen .inbox-jump').click();
  await wait(() => document.getElementById(messageId) && !scroller().matches('[aria-busy="true"]'), 'return to the conversation');
  await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  const destination = document.getElementById(messageId).getBoundingClientRect(), viewport = scroller().getBoundingClientRect();
  if (destination.bottom <= viewport.top || destination.top >= viewport.bottom) throw new Error('native Inbox did not scroll to its reply');
  const cleanup = longRow();
  cleanup.querySelector('[aria-label="Delete"]').click();
  await wait(() => cleanup.querySelector('button[type="submit"]'), 'open delete');
  cleanup.querySelector('button[type="submit"]').click();
  await wait(() => !document.getElementById(cleanup.id), 'test message removed');
  return { localScope, saved: !!send && /^[a-f0-9]{64}$/.test(send.args.retryToken),
    sealedFirst,
    composerRetired: composer.value === '', noLegacy: !calls.some(call => ['durable_send_context','get_inbox'].includes(call.command)),
    founderContact, ownerAudit, heldAudit, heldCheck, decisionControl, pendingRemovalControl,
    noUnavailableControls: !document.querySelector('.dm-circle:enabled,.join-channel'),
    noOverflow: document.documentElement.scrollWidth <= innerWidth };
})()`;
