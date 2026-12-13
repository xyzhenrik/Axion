# Tiny HTTP agent so the host can run commands and move files (no OpenSSH server needed:
# it is a Feature on Demand and the guest is offline). Runs elevated in the interactive
# session, so GUI programs started through it are visible on the VM screen.
#   GET  /ping                      -> "ok"
#   POST /run?timeout=60&detach=0   body = cmd.exe command line -> JSON {exit,out}
#   PUT  /file?path=C:\x\y          body = bytes
#   GET  /file?path=C:\x\y          -> bytes
# Every request needs the header X-Token (C:\axion-agent\token.txt).
Add-Type -AssemblyName System.Web
$token = (Get-Content C:\axion-agent\token.txt -Raw).Trim()
$listener = New-Object System.Net.HttpListener
$listener.Prefixes.Add('http://+:8765/')
$listener.Start()
$oem = [Text.Encoding]::GetEncoding([Globalization.CultureInfo]::CurrentCulture.TextInfo.OEMCodePage)

function Reply($ctx, [int]$code, [byte[]]$bytes, [string]$type = 'application/octet-stream') {
    $ctx.Response.StatusCode = $code
    $ctx.Response.ContentType = $type
    $ctx.Response.ContentLength64 = $bytes.Length
    $ctx.Response.OutputStream.Write($bytes, 0, $bytes.Length)
    $ctx.Response.OutputStream.Close()
}
function ReplyText($ctx, [int]$code, [string]$text, [string]$type = 'text/plain; charset=utf-8') {
    Reply $ctx $code ([Text.Encoding]::UTF8.GetBytes($text)) $type
}

while ($listener.IsListening) {
    $ctx = $listener.GetContext()
    try {
        $req = $ctx.Request
        if ($req.Headers['X-Token'] -ne $token) { ReplyText $ctx 403 'forbidden'; continue }
        $q = [System.Web.HttpUtility]::ParseQueryString($req.Url.Query)
        $ms = New-Object IO.MemoryStream
        $req.InputStream.CopyTo($ms)
        $body = $ms.ToArray()
        switch ($req.Url.AbsolutePath) {
            '/ping' { ReplyText $ctx 200 'ok' }
            '/run' {
                $cmd = [Text.Encoding]::UTF8.GetString($body)
                $timeout = if ($q['timeout']) { [int]$q['timeout'] } else { 60 }
                $psi = New-Object Diagnostics.ProcessStartInfo
                $psi.FileName = 'cmd.exe'
                $psi.Arguments = '/d /s /c "' + $cmd + '"'
                if ($q['detach'] -eq '1') {
                    $psi.UseShellExecute = $true
                    $p = [Diagnostics.Process]::Start($psi)
                    ReplyText $ctx 200 (ConvertTo-Json -Compress @{ exit = 0; out = "started pid $($p.Id)" }) 'application/json; charset=utf-8'
                } else {
                    $psi.UseShellExecute = $false
                    $psi.RedirectStandardOutput = $true
                    $psi.RedirectStandardError = $true
                    $psi.StandardOutputEncoding = $oem
                    $psi.StandardErrorEncoding = $oem
                    $psi.CreateNoWindow = $true
                    $p = [Diagnostics.Process]::Start($psi)
                    $so = $p.StandardOutput.ReadToEndAsync()
                    $se = $p.StandardError.ReadToEndAsync()
                    if (-not $p.WaitForExit($timeout * 1000)) {
                        & taskkill /T /F /PID $p.Id | Out-Null
                        ReplyText $ctx 200 (ConvertTo-Json -Compress @{ exit = -1; out = "TIMEOUT after $timeout s" }) 'application/json; charset=utf-8'
                    } else {
                        $p.WaitForExit()
                        ReplyText $ctx 200 (ConvertTo-Json -Compress @{ exit = $p.ExitCode; out = $so.Result + $se.Result }) 'application/json; charset=utf-8'
                    }
                }
            }
            '/file' {
                $path = $q['path']
                if ($req.HttpMethod -eq 'PUT') {
                    $dir = Split-Path $path -Parent
                    if ($dir) { New-Item -ItemType Directory -Force $dir | Out-Null }
                    [IO.File]::WriteAllBytes($path, $body)
                    ReplyText $ctx 200 'ok'
                } elseif (Test-Path -LiteralPath $path -PathType Leaf) {
                    Reply $ctx 200 ([IO.File]::ReadAllBytes($path))
                } else {
                    ReplyText $ctx 404 'not found'
                }
            }
            default { ReplyText $ctx 404 'unknown endpoint' }
        }
    } catch {
        try { ReplyText $ctx 500 ($_ | Out-String) } catch { }
    }
}
