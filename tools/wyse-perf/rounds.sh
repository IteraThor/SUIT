#!/bin/bash
# Reboot rounds (kernel args, gnome-shell env), driven from another PC (a reboot ends any script on the Wyse itself).
#   ./rounds.sh USER@HOST [ROUND...]      results land in ~/wyse-perf/results/ROUND on the Wyse
# Each round: apply -> reboot -> boot timing + tests -> undo. The undo of the last
# reboot round takes effect at the final reboot.
set -u
H=$1; shift; ONLY="$*"
T="raw latency_gtk latency_chrome osk osk_load3 smooth launch"
want() { [ -z "$ONLY" ] || [[ " $ONLY " == *" $1 "* ]]; }
s() { ssh -o ConnectTimeout=10 -o ServerAliveInterval=15 -o BatchMode=yes "$H" "$@"; }
log() { echo "$(date +%T) $*"; s "echo '$(date +%T) $*' >> ~/wyse-perf/tweaks.log"; }
reboot_wait() {
  s 'sudo -n systemctl reboot' || true
  sleep 40
  until s true 2>/dev/null; do sleep 5; done
  until s 'pgrep -u autodarts -x gnome-shell >/dev/null && [ -S /run/user/1000/wayland-0 ]' 2>/dev/null; do sleep 5; done
  sleep 60   # autostart, Autodarts, AutoGlow settle like on a real start
}
measure() {  # measure LABEL TESTS...
  local l=$1; shift
  s "mkdir -p ~/wyse-perf/results/$l; cat /proc/cmdline > ~/wyse-perf/results/$l/cmdline.txt; ~/wyse-perf/boot.sh > ~/wyse-perf/results/$l/boot.txt 2>&1"
  s "QUICK=1 ~/wyse-perf/run.sh $l $*"
}
round() {  # round LABEL APPLY UNDO TESTS...  (APPLY before the reboot, UNDO after the tests)
  local l=$1 apply=$2 undo=$3; shift 3
  want "$l" || return 0
  echo "== round $l $(date +%T)"
  [ -n "$apply" ] && { s "$apply"; log "round $l applied"; }
  reboot_wait
  measure "$l" "$@"
  s "~/wyse-perf/shellenv.sh show > ~/wyse-perf/results/$l/shellenv.txt 2>&1"
  [ -n "$undo" ] && { s "$undo"; log "round $l undone"; }
}
G() { echo "sudo -n grubby --update-kernel=ALL --$1=$2"; }
E() { echo "~/wyse-perf/shellenv.sh $1 $2"; }
U="raw latency_gtk latency_chrome osk latency_gtk_load3 latency_chrome_load3 osk_load3 smooth launch"
S="latency_gtk latency_chrome osk latency_gtk_load3 latency_chrome_load3 osk_load3 smooth"

# a GDM restart does not auto-login again, so session (gnome-shell env) tweaks get a reboot too
round reboot-control "" "" $U
round kms-rt "$(E kms-rt on)" "$(E kms-rt off)" $S
round kms-user "$(E kms-user on)" "$(E kms-user off)" $S
round glthread "$(E glthread on)" "$(E glthread off)" $S
round mitigations-off "$(G args mitigations=off)" "$(G remove-args mitigations=off)" $U mempress
round init-on-alloc-0 "$(G args init_on_alloc=0)" "$(G remove-args init_on_alloc=0)" $U mempress
round i915-dc-off "$(G args i915.enable_dc=0)" "$(G remove-args i915.enable_dc=0)" latency_gtk latency_chrome osk smooth video
echo "== final reboot (undo) $(date +%T)"; reboot_wait; s 'cat /proc/cmdline; ~/wyse-perf/shellenv.sh show'
echo "rounds done $(date +%T)"
