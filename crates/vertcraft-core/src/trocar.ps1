# Ajudante da atualização no Windows. Tudo chega por variável de
# ambiente: nenhum caminho entra no texto do comando, então espaço,
# acento, aspa e colchete no nome da pasta não mudam nada.
$ErrorActionPreference = 'Stop'
$pacote = $env:VERTCRAFT_PACOTE
$pasta = $env:VERTCRAFT_PASTA
$velhos = @()
try {
    Wait-Process -Id ([int]$env:VERTCRAFT_PID) -Timeout 30 -ErrorAction SilentlyContinue
    if ($pacote -like '*.exe') {
        Start-Process -FilePath $pacote -ArgumentList '/S' -Wait
    } else {
        $tmp = "$pacote.extraido"
        if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Recurse -Force }
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        [IO.Compression.ZipFile]::ExtractToDirectory($pacote, $tmp)
        # O pacote traz tudo dentro da pasta VertCraft.
        $novos = Join-Path $tmp 'VertCraft'
        if (-not (Test-Path -LiteralPath (Join-Path $novos 'vertcraft.exe'))) {
            throw 'pacote sem vertcraft.exe'
        }
        foreach ($novo in Get-ChildItem -LiteralPath $novos -File) {
            $destino = Join-Path $pasta $novo.Name
            if (Test-Path -LiteralPath $destino) {
                # Mudar o nome funciona até com o programa em uso (o MCP,
                # por exemplo); escrever por cima, não.
                $velho = "$destino.antigo"
                if (Test-Path -LiteralPath $velho) { Remove-Item -LiteralPath $velho -Force }
                [IO.File]::Move($destino, $velho)
                $velhos += $destino
            }
            [IO.File]::Copy($novo.FullName, $destino)
        }
    }
} catch {
    # Volta tudo como estava: versão antiga inteira, nunca pela metade.
    foreach ($destino in $velhos) {
        if (Test-Path -LiteralPath $destino) { Remove-Item -LiteralPath $destino -Force }
        [IO.File]::Move("$destino.antigo", $destino)
    }
    $velhos = @()
    "$_" | Out-File -LiteralPath "$pacote.erro.txt" -Encoding utf8
} finally {
    $ErrorActionPreference = 'SilentlyContinue'
    foreach ($destino in $velhos) { Remove-Item -LiteralPath "$destino.antigo" -Force }
    if ($tmp) { Remove-Item -LiteralPath $tmp -Recurse -Force }
    Remove-Item -LiteralPath $pacote -Force
    [Diagnostics.Process]::Start($env:VERTCRAFT_EXE) | Out-Null
}
