#!/usr/bin/env bash
# Explicit KVM only. No default peripherals, disk, host shares or network.
set -euo pipefail
exec timeout 550 qemu-system-x86_64 \
    -no-user-config -nodefaults -display none -no-reboot \
    -accel kvm -cpu host -smp 3 -m 5120 -nic none -monitor none \
    -device virtio-rng-pci -serial stdio -kernel kernel -initrd initrd \
    -append 'console=ttyS0,115200n8 quiet panic=-1 init=/init rdinit=/init' </dev/null
