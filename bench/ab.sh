#!/bin/bash
# usage: ab.sh <rounds> <bin...> -- <case...>   interleaved, CAP (45) s cap per run
n=$1; shift; bins=(); while [ "$1" != "--" ]; do bins+=("$1"); shift; done; shift
for ((i=1;i<=n;i++)); do for c in "$@"; do for b in "${bins[@]}"; do
 l=$(sysctl -n vm.loadavg | awk '{print $2}')
 o=$(/usr/bin/time -l nice -n 10 perl -e 'alarm($ENV{CAP}||45); exec @ARGV' .work/bin/$b $c 2>&1); rc=$?
 [ -f .work/$c.tsv ] && [ $rc = 0 ] && cp .work/$c.tsv .work/$b-$c.tsv
 echo "$b $c load=$l rc=$rc $(echo "$o" | grep -o 'open=[^ ]*' ) $(echo "$o" | grep 'ms median' | cut -d' ' -f1-5 | tr '\n' ' ') rss=$(echo "$o" | awk '/maximum resident/{printf "%.0fMiB",$1/1048576}')"
done; done; done
