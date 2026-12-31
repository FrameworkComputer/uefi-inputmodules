#!/usr/bin/env bash
# Run inputmodules.efi in QEMU the way the BIOS does: without a console and
# without a shell. See dxe-test/src/main.rs.
#
#   scripts/dxe-test.sh [inputmodules.efi]
#
# Defaults to the release build. Exits 0 if the app returned, 1 if it crashed
# or hung. Set OVMF_CODE to pick the firmware.
set -euo pipefail
cd "$(dirname "$0")/.."

APP=${1:-target/x86_64-unknown-uefi/release/inputmodules.efi}
[ -f "$APP" ] || { echo "$APP not found, build it with 'make release'"; exit 2; }

if [ -z "${OVMF_CODE:-}" ]; then
    for f in ovmf/OVMF_CODE.fd /usr/share/OVMF/OVMF_CODE_4M.fd /usr/share/OVMF/OVMF_CODE.fd \
             /usr/share/edk2/ovmf/OVMF_CODE.fd /usr/share/edk2/x64/OVMF_CODE.4m.fd \
             /usr/share/edk2-ovmf/x64/OVMF_CODE.fd /usr/share/qemu/ovmf-x86_64-code.bin; do
        [ -f "$f" ] && { OVMF_CODE=$f; break; }
    done
fi
[ -n "${OVMF_CODE:-}" ] || { echo "OVMF not found, set OVMF_CODE"; exit 2; }
# The matching variable store: same size, next to the code
OVMF_VARS=${OVMF_VARS:-$(echo "$OVMF_CODE" | sed 's/CODE/VARS/; s/code/vars/')}

(cd dxe-test && cargo build --release --target x86_64-unknown-uefi)

OUT=target/dxe-test
rm -rf "$OUT"; mkdir -p "$OUT/esp/efi/boot"
cp dxe-test/target/x86_64-unknown-uefi/release/dxe-test.efi "$OUT/esp/efi/boot/bootx64.efi"
cp "$APP" "$OUT/esp/inputmodules.efi"
cp "$OVMF_VARS" "$OUT/vars.fd"

echo "Running $APP with $OVMF_CODE"
# -no-reboot: a triple fault ends QEMU instead of looping through reboots
timeout 30 qemu-system-x86_64 -machine q35 -m 1024 -display none -no-reboot -net none \
    -drive if=pflash,format=raw,readonly=on,file="$OVMF_CODE" \
    -drive if=pflash,format=raw,file="$OUT/vars.fd" \
    -drive format=raw,file=fat:rw:"$OUT/esp" \
    -debugcon file:"$OUT/debug.log" -global isa-debugcon.iobase=0x402 \
    -serial file:"$OUT/serial.log" || true

grep -a "dxe-test:" "$OUT/serial.log" | tr -d '\r' || true
if grep -aq "dxe-test: PASS" "$OUT/serial.log"; then
    exit 0
fi
echo "dxe-test: FAIL, inputmodules.efi didn't return. OVMF's log: $OUT/debug.log"
grep -a -m3 -E "X64 Exception|ASSERT" "$OUT/debug.log" || true
exit 1
