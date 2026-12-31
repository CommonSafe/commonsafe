# Deliberate close of a persistent Windows test vault

Only the existing opt-in persistent Debug fixture participates. The dialog
keeps a dirty bit for a new or successfully changed editing session and clears
it when that session's save is acknowledged or the vault locks. An edit API
that reports success for a no-op can conservatively mark the session dirty.
The bit records applied operations, without inspecting unapplied field text.

The window close button, system-menu Close, and Escape request close through
one path. A clean close follows the existing path. Dirty close shows an inline
choice in the current dialog, with keyboard focus on Keep open. Discard changes
and close requires a separate explicit action. Repeating Close does not select
Discard. The inline design keeps focus within the same top-level window.
Save remains an explicit action. An in-flight save disables Discard until
the save settles. A save acknowledgement clears a pending confirmation
without closing the window.

Manual lock, deactivation, minimization, idle timeout, OS session loss and
suspend continue through the existing immediate lock path. Lock clears the
presentation state before it can be reused. The close choice uses no modal
window, stores no field values, and changes no filesystem or save policy.

A portable state test covers clean and dirty close, acknowledgement, refusal,
cancellation, discard and lock. Native acceptance additionally needs a Windows
Debug fixture build and explicit keyboard, timeout and window-close checks.

The three close-choice control IDs are shared numeric resource identifiers in
`windows/resource.h`, used by both C++ and the Windows resource script
`client.rc`. Microsoft's [RC preprocessor documentation](https://learn.microsoft.com/en-us/windows/win32/menurc/preprocessor-directives)
describes the shared preprocessor convention. RC does not interpret C++
`constexpr` or enum declarations as resource symbol definitions. Keep a single
definition per ID rather than duplicating the values across the two compilers.
