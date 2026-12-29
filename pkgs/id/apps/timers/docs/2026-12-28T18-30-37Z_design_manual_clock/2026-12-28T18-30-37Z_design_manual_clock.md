# Manual clock for Timers

Graph release demos (#32440) run the admitted app with a fixed input script
and no permission to read the time or schedule alarms. The existing `now`
command answers a pending time request, but the guest has already requested
host access by that point.

Add an explicit `manual <unix ms>` command for idle sessions. Apply timed
commands immediately, advance only on `now`, and ring due timers in the app.
Label this clock in the view. Save manual sessions under a distinct tag so
older hosts cannot interpret simulated timers as real alarms. Keep the
default host snapshot and capability protocol unchanged. Allow `host` to
return to normal operation once the user has removed all timers.

**Verified when** the Roc tests show that the form examples pause tea at
four minutes, leave Pomodoro running and survive a save and reload without
any host requests. The same tests must show that live work prevents a mode
change, manual time can advance after reload, and switching back resumes
normal host requests.
