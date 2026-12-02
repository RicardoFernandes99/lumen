# Tests OpenSubtitles.com subtitle search with different language codes.
# Searching does NOT use your daily download quota.
# Usage:  powershell -ExecutionPolicy Bypass -File .\test-opensubs.ps1

[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$apiKey = Read-Host "OpenSubtitles API key"
$movie  = Read-Host "IMDb id (e.g. tt0133093) or movie title"

# Build the search part. The API wants lowercase, alphabetically ordered params,
# and a numeric IMDb id without 'tt' / leading zeros.
if ($movie -match '^\s*(tt)?(\d+)\s*$') {
    $idNum = [int64]$Matches[2]
    $searchParam = "imdb_id=$idNum"
} else {
    $searchParam = "query=" + [uri]::EscapeDataString($movie.Trim().ToLower())
}

$headers = @{
    "Api-Key"    = $apiKey.Trim()
    "User-Agent" = "SubLangTest v1.0"
    "Accept"     = "application/json"
}

# Codes an app might send for Portuguese, plus English as a control.
$codes = @("en", "pt", "pt-pt", "pt-br", "por", "pob", "pt-pt,pt-br")

foreach ($code in $codes) {
    # imdb_id < languages < query  (alphabetical order)
    if ($searchParam -like "imdb_id=*") {
        $qs = "$searchParam&languages=$code"
    } else {
        $qs = "languages=$code&$searchParam"
    }
    $url = "https://api.opensubtitles.com/api/v1/subtitles?$qs"

    Write-Host ""
    Write-Host "=== languages=$code ===" -ForegroundColor Cyan
    try {
        $r = Invoke-RestMethod -Uri $url -Headers $headers -Method Get
        Write-Host ("Results: {0}" -f $r.total_count) -ForegroundColor Green
        $r.data | Select-Object -First 3 | ForEach-Object {
            $a = $_.attributes
            Write-Host ("  [{0}] {1}  (title: {2})" -f $a.language, $a.release, $a.feature_details.title)
        }
    } catch {
        $status = $null
        if ($_.Exception.Response) { $status = [int]$_.Exception.Response.StatusCode }
        Write-Host ("ERROR {0}: {1}" -f $status, $_.Exception.Message) -ForegroundColor Red
    }
}

Write-Host ""
Write-Host "Done. If 'pt-pt' / 'pt-br' return results but 'pt' or 'por' return 0 or an error," -ForegroundColor Yellow
Write-Host "the app is most likely sending one of those old/short codes." -ForegroundColor Yellow
