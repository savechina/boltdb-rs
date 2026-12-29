# Only inside the disposable Debian package container.
set -eu
test -f /.dockerenv && test -d /out || exit 2
echo 'deb https://deb.debian.org/debian bookworm main' > /tmp/list.list
echo 'Dir::Etc::SourceList "/tmp/list.list"; Dir::Etc::SourceParts "-";' > /etc/apt/apt.conf.d/98local
apt-get update
apt-get install -y --no-install-recommends cpio kmod dmsetup xfsprogs e2fsprogs busybox-static
arch=$(dpkg --print-architecture)
case "$arch" in
    arm64) triplet=aarch64-linux-gnu; loader=/lib/ld-linux-aarch64.so.1 ;;
    amd64) triplet=x86_64-linux-gnu; loader=/lib64/ld-linux-x86-64.so.2 ;;
    *) exit 2 ;;
esac
pkg=$(apt-cache depends "linux-image-$arch" |awk '/Depends: linux-image-/{print $2;exit}')
cd /tmp; apt-get download "$pkg"
dpkg-deb -x linux-image-*.deb /tmp/k
cp -R /tmp/k/lib/modules /lib/
ver=$(ls /lib/modules|head -1); depmod "$ver"
cp /tmp/k/boot/config-* /out/kconfig; cp /tmp/k/boot/vmlinuz-* /out/vmlinuz
chmod 0644 /out/vmlinuz
file /out/vmlinuz
mkdir -p /tmp/base/{bin,lib,dev,sys,proc,tmp,run,etc,root,var,usr}
cd /tmp/base
cp /bin/busybox bin/
for f in /sbin/{dmsetup,mkfs.ext4,mkfs.xfs,blkid,blockdev,losetup,modprobe} /bin/{mount,umount}; do
 cp -L "$f" bin/
 ldd "$f"|awk '/=> \//{print $3} $1~/^\//{print $1}'|while read file; do cp -L --parents "$file" .; done
done
cp -L --parents "/lib/$triplet/libgcc_s.so.1" "$loader" .
cp /etc/mke2fs.conf etc/
for mod in crc32c_generic virtio_pci virtio_console dm_flakey loop ext4 xfs; do modprobe -S "$ver" --show-depends "$mod" |awk '/insmod/{print $2}'|while read file; do cp --parents "$file" .; done; done
mkdir -p lib/modules/$ver; cp /lib/modules/$ver/modules.* lib/modules/$ver/
find .|cpio -o -H newc > /out/base.cpio
