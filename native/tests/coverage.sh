#!/bin/sh
# Read the output from cargo test --bin chronopin inventory -- --nocapture
set -eu
awk '
/^method (matched|missing) / {
    key=$4
    if($2=="matched"){done[key]=done[key] " " $3; hits++}
    else{pending[key]=pending[key] " " $3}
    count++
}
/^(matched|missing) src\/app\// {
    if($2~/page.tsx$/){page[++pages]=$2;status[pages]=$1;phits+=($1=="matched")}
    else{api[++routes]=$2;rhits+=($1=="matched");full+=(pending[$2]=="")}
}
END{
    if(routes!=273||pages!=80||count!=441){print "Incomplete inventory output" > "/dev/stderr";exit 1}
    print "# Rust route coverage\n"
    print "Compared with Git revision `6765693`. The test sends each original method to the Axum router with application handlers intercepted. A match requires the correct route pattern and HTTP method. These numbers measure registration only. See [page notes](PAGES.md) and [jobs inventory](jobs/INVENTORY.md) for functional limitations.\n"
    printf "The router matches **%d of %d API methods**, at least one method on %d of %d API paths, and every original method on %d paths. It also matches %d of %d page paths after removing language prefixes and route groups.\n\n",hits,count,rhits,routes,full,phits,pages
    print "## API methods\n\n| Reference path | Registered | Missing |\n|---|---|---|"
    for(i=1;i<=routes;i++){
        key=api[i];path=key;sub(/^src\/app/,"",path);sub(/\/route.ts$/,"",path)
        printf "| `%s` |%s |%s |\n",path,done[key],pending[key]
    }
    print "\n## Pages\n\n| Original source | Route |\n|---|---|"
    for(i=1;i<=pages;i++)printf "| `%s` | %s |\n",page[i],status[i]
}' "$@"
