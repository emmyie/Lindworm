#!/bin/sh
# Stands in for MinGW's dlltool: makes a library from a list of functions, with
# the linker that comes with Rust.
while [ $# -gt 0 ]; do
    case "$1" in
        -d) list=$2; shift ;;
        -D) name=$2; shift ;;
        -l) library=$2; shift ;;
    esac
    shift
done
# Without the first line, the program would look for a file without a name.
{ echo "LIBRARY $name"; cat "$list"; } > "$list.named" || exit 1
exec "$LINDWORM_LINKER" -flavor link /lib "/def:$list.named" "/out:$library" /machine:x64
