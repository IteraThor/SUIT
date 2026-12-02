#!/bin/bash
# Runtime tweaks for the study: ./tweak.sh NAME on|off   (off restores the value seen before 'on')
# Boot-time tweaks (kernel parameters) are applied with grubby, see the report.
set -u
N=$1; A=$2
SAVE=$HOME/wyse-perf/saved; mkdir -p "$SAVE"
export DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$(id -u)/bus
sw() { sudo -n sh -c "echo $2 > $1"; }   # sysfs write
save() { [ -f "$SAVE/$1" ] || cat "$2" > "$SAVE/$1" 2>/dev/null || sudo -n cat "$2" > "$SAVE/$1"; }
restore() { [ -f "$SAVE/$1" ] && sudo -n sh -c "cat '$SAVE/$1' > '$2'"; rm -f "$SAVE/$1"; }
cstates() {  # disable every idle state with index >= $1 (99 = none)
  for c in /sys/devices/system/cpu/cpu[0-9]*/cpuidle/state*; do
    i=${c##*state}; v=0; [ "$i" -ge "$1" ] && v=1; sw $c/disable $v; done; }
zram() {  # rebuild the zram swap with compressor $1 (udev probes the new device: settle + retry)
  sudo -n swapoff /dev/zram0; sw /sys/block/zram0/reset 1; sw /sys/block/zram0/comp_algorithm "$1"
  sw /sys/block/zram0/disksize "$(awk '/MemTotal/{print $2*1024}' /proc/meminfo)"
  for i in 1 2 3 4 5; do udevadm settle; sudo -n mkswap -q /dev/zram0 && sudo -n swapon -p 100 /dev/zram0 && break; sleep 1; done
  grep -q zram0 /proc/swaps || echo "zram swap NOT active" >&2; }
case "$N:$A" in
  none:*) ;;
  gpufloor:on)  sw /sys/class/drm/card1/gt_min_freq_mhz "$(cat /sys/class/drm/card1/gt_RP0_freq_mhz)";;
  gpufloor:off) sw /sys/class/drm/card1/gt_min_freq_mhz "$(cat /sys/class/drm/card1/gt_RPn_freq_mhz)";;
  c1e:on) cstates 3;;     # C6 and deeper off (POLL C1 C1E left)
  c1:on)  cstates 2;;     # only C1
  poll:on) cstates 1;;    # never idle (idle=poll equivalent)
  c1e:off|c1:off|poll:off) cstates 99;;
  # what SUIT's Performance Tweaks switch ships: a 100 us PM QoS request (suit-cpu-latency.service), as a transient unit
  qos100:on) sudo -n systemd-run --quiet --unit=wyseperf-qos /bin/sh -c 'exec 3>/dev/cpu_dma_latency && printf 64 >&3 && exec sleep infinity';;
  qos100:off) sudo -n systemctl stop wyseperf-qos.service;;
  tuned-*:on) cat /etc/tuned/active_profile > "$SAVE/tuned"; sudo -n tuned-adm profile "${N#tuned-}";;
  tuned-*:off) sudo -n tuned-adm profile "$(cat "$SAVE/tuned")"; rm -f "$SAVE/tuned";;
  preempt:on)  save preempt /sys/kernel/debug/sched/preempt; sw /sys/kernel/debug/sched/preempt full;;
  preempt:off) sw /sys/kernel/debug/sched/preempt lazy; rm -f "$SAVE/preempt";;
  slice:on)  save slice /sys/kernel/debug/sched/base_slice_ns; sw /sys/kernel/debug/sched/base_slice_ns 1000000;;
  slice:off) restore slice /sys/kernel/debug/sched/base_slice_ns;;
  autogroup:on)  sudo -n sysctl -q kernel.sched_autogroup_enabled=0;;
  autogroup:off) sudo -n sysctl -q kernel.sched_autogroup_enabled=1;;
  shellnice:on)  # every gnome-shell thread at nice 0 (main, input, GL driver) -> -10; KMS thread keeps its -15
            ps -L -o tid=,ni= -p "$(pgrep -x gnome-shell)" > "$SAVE/shellnice"
            awk '$2 == 0 {print $1}' "$SAVE/shellnice" | xargs -r sudo -n renice -n -10 -p >/dev/null;;
  shellnice:off) while read -r tid ni; do sudo -n renice -n "$ni" -p "$tid" >/dev/null 2>&1; done < "$SAVE/shellnice"
            rm -f "$SAVE/shellnice";;
  rapl:on)  save pl1 /sys/class/powercap/intel-rapl:0/constraint_0_power_limit_uw; save pl2 /sys/class/powercap/intel-rapl:0/constraint_1_power_limit_uw
            save pl2t /sys/class/powercap/intel-rapl:0/constraint_1_time_window_us
            sw /sys/class/powercap/intel-rapl:0/constraint_0_power_limit_uw 25000000
            sw /sys/class/powercap/intel-rapl:0/constraint_1_power_limit_uw 30000000;;
  rapl:off) restore pl1 /sys/class/powercap/intel-rapl:0/constraint_0_power_limit_uw
            restore pl2 /sys/class/powercap/intel-rapl:0/constraint_1_power_limit_uw; rm -f "$SAVE/pl2t";;
  thp-always:on|thp-never:on) save thp /sys/kernel/mm/transparent_hugepage/enabled
            sw /sys/kernel/mm/transparent_hugepage/enabled "${N#thp-}";;
  thp-*:off) sw /sys/kernel/mm/transparent_hugepage/enabled madvise; rm -f "$SAVE/thp";;
  zstd:on|lz4:on) zram "$N";;
  zstd:off|lz4:off) zram lzo-rle;;
  swappy:on)  sysctl -n vm.swappiness vm.page-cluster > "$SAVE/swappy"; sudo -n sysctl -q vm.swappiness=180 vm.page-cluster=0;;
  swappy:off) set -- $(cat "$SAVE/swappy"); sudo -n sysctl -q vm.swappiness=$1 vm.page-cluster=$2; rm -f "$SAVE/swappy";;
  io-none:on|io-mq-deadline:on|io-kyber:on) sw /sys/block/mmcblk0/queue/scheduler "${N#io-}";;
  io-*:off) sw /sys/block/mmcblk0/queue/scheduler bfq;;
  osk-*:on) K=${N#osk-}; F=$HOME/.config/suit/osk.json; cp -n "$F" "$SAVE/osk.json"
            python3 -I -c "import json,sys; f=sys.argv[1]; d=json.load(open(f)); d[sys.argv[2]]=False; json.dump(d,open(f,'w'),indent=2)" "$F" "$K";;
  osk-*:off) cp "$SAVE/osk.json" "$HOME/.config/suit/osk.json" && rm -f "$SAVE/osk.json";;
  debloat:on)   # background services nobody on a dart PC needs (mask --runtime: gone after reboot)
            systemctl --user mask --runtime --now gnome-software.service evolution-addressbook-factory.service \
              evolution-calendar-factory.service evolution-source-registry.service >/dev/null 2>&1
            sudo -n systemctl mask --runtime --now dnf5daemon-server.service stratisd.service fwupd.service packagekit.service >/dev/null 2>&1;;
  debloat:off)  systemctl --user unmask --runtime gnome-software.service evolution-addressbook-factory.service \
              evolution-calendar-factory.service evolution-source-registry.service
            sudo -n systemctl unmask --runtime dnf5daemon-server.service stratisd.service fwupd.service packagekit.service
            sudo -n systemctl start stratisd.service; systemctl --user start gnome-software.service;;
  anim:on)  gsettings set org.gnome.desktop.interface enable-animations false;;
  anim:off) gsettings set org.gnome.desktop.interface enable-animations true;;
  *) echo "unknown $N $A"; exit 2;;
esac
echo "$(date +%T) tweak $N $A" >> "$HOME/wyse-perf/tweaks.log"
