# Ajudante da atualização no Linux: sh -c "$ESTE" vertcraft PID PACOTE PASTA EXE
# Os caminhos chegam como argumentos, nunca dentro do texto do comando.
pid=$1 pacote=$2 pasta=$3 exe=$4
n=0
while kill -0 "$pid" 2>/dev/null && [ "$n" -lt 150 ]; do
    sleep 0.2
    n=$((n + 1))
done
# Extrai ao lado antes de tocar em qualquer arquivo: pacote ruim ou disco
# cheio deixam a versão antiga inteira.
tmp="$pasta/.atualizacao"
velho="$pasta/.anterior"
rm -rf "$tmp"
if mkdir "$tmp" && tar -xzf "$pacote" -C "$tmp" --strip-components=1 && [ -f "$tmp/vertcraft" ]; then
    rm -rf "$velho"
    certo=sim
    mkdir "$velho" || certo=nao
    for novo in "$tmp"/*; do
        [ "$certo" = sim ] || break
        nome=${novo##*/}
        if [ -e "$pasta/$nome" ]; then
            mv -f "$pasta/$nome" "$velho/$nome" || certo=nao
        fi
        [ "$certo" = nao ] || mv -f "$novo" "$pasta/$nome" || certo=nao
    done
    if [ "$certo" = nao ]; then
        # Parou no meio: cada arquivo guardado volta para o lugar.
        for antigo in "$velho"/*; do
            [ -e "$antigo" ] && mv -f "$antigo" "$pasta/${antigo##*/}"
        done
    fi
    chmod +x "$pasta/vertcraft" "$pasta/vertcraft-cli" "$pasta/vertcraft-mcp" 2>/dev/null
    # Se algo não voltou, a cópia fica: melhor sobrar pasta que faltar programa.
    if [ "$certo" = sim ]; then rm -rf "$velho"; else rmdir "$velho" 2>/dev/null; fi
fi
rm -rf "$tmp"
rm -f "$pacote"
exec "$exe"
