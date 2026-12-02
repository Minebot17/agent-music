<#
.SYNOPSIS
  Download the free sound libraries agent-music plays into .\sounds (Windows PowerShell 5.1+ / PowerShell 7).

.EXAMPLE
  .\scripts\fetch_sounds.ps1                     # recommended set: soundfont drums piano impulses (~1.1 GB download)
  .\scripts\fetch_sounds.ps1 orchestra sax       # pick libraries by name
  .\scripts\fetch_sounds.ps1 all                 # everything that can be downloaded by a script (~7 GB on disk)
  .\scripts\fetch_sounds.ps1 -List               # what is available
  .\scripts\fetch_sounds.ps1 all -DryRun         # print the commands only

  Needs git, curl.exe and tar.exe (both ship with Windows 10 1803 and later). Libraries that are
  already present are skipped. Sources and licences: sounds\CREDITS.md. The METAL-GTX guitar and
  Standard Bass libraries cannot be fetched by a script; see sounds\CREDITS.md for the manual steps.
#>
param(
  [Parameter(ValueFromRemainingArguments = $true)][string[]]$Libraries,
  [switch]$List,
  [switch]$DryRun
)
$ErrorActionPreference = 'Stop'

$Root = Split-Path -Parent $PSScriptRoot
$Sounds = if ($env:SOUNDS_DIR) { $env:SOUNDS_DIR } else { Join-Path $Root 'sounds' }

$All = 'soundfont', 'drums', 'piano', 'impulses', 'orchestra', 'sax', 'tuba', 'banjo', 'jazzdrums'
$Default = 'soundfont', 'drums', 'piano', 'impulses'
$Descriptions = @{
  soundfont = 'MuseScore General SoundFont - 309 General MIDI instruments (MIT, 216 MB)'
  drums     = 'MuldjordKit - multi-microphone rock drum kit (CC-BY-4.0, 347 MB)'
  piano     = 'Salamander Grand Piano V3 (CC-BY-3.0, 489 MB download, 1.2 GB unpacked)'
  impulses  = 'EMT 140 plate (CC-BY) + Voxengo halls and rooms - impulse responses for the convolver (34 MB)'
  orchestra = 'VSCO-2 CE chamber orchestra - strings, brass, woodwinds, harp, timpani, mallets (CC0, 3.1 GB)'
  sax       = 'MTG Solo Saxophones (CC-BY-4.0, 108 MB) + Weresax alto (CC0, 195 MB)'
  tuba      = 'War Tuba - solo tuba and tuba trio (CC0, 138 MB)'
  banjo     = 'FlameStudios Kay 5-string banjo (GPL-3.0, 406 MB)'
  jazzdrums = 'Virtuosity Drums - jazz kit played with sticks (CC0, 1.2 GB)'
}

function Invoke-Step([string]$Exe, [string[]]$Arguments) {
  Write-Host "+ $Exe $($Arguments -join ' ')"
  if (-not $DryRun) {
    & $Exe @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Exe failed with exit code $LASTEXITCODE" }
  }
}

function Test-Installed([string]$Name) {
  if (Test-Path (Join-Path $Sounds $Name)) { Write-Host "  already installed: sounds\$Name"; return $true }
  return $false
}

function Get-File([string]$Url, [string]$File) {
  Invoke-Step 'curl.exe' @('-fL', '--retry', '3', '-o', $File, $Url)
}

function Copy-Repo([string]$Url, [string]$Folder, [string]$Branch) {
  if (Test-Installed $Folder) { return }
  $dir = Join-Path $Sounds $Folder
  $gitArgs = @('-c', 'core.autocrlf=false', 'clone', '--depth', '1')
  if ($Branch) { $gitArgs += @('--branch', $Branch) }
  Invoke-Step 'git' ($gitArgs + @($Url, $dir))
  Write-Host "+ remove $dir\.git"
  if (-not $DryRun) { Remove-Item -Recurse -Force (Join-Path $dir '.git') }
}

function Get-Library([string]$Name) {
  Write-Host "== ${Name}: $($Descriptions[$Name])"
  switch ($Name) {
    'soundfont' {
      if (Test-Installed 'MuseScore_General.sf2') { return }
      $base = 'http://ftp.osuosl.org/pub/musescore/soundfont/MuseScore_General'
      Get-File "$base/MuseScore_General.sf2" (Join-Path $Sounds 'MuseScore_General.sf2')
      if (-not (Test-Path (Join-Path $Sounds 'MuseScore_General_License.md'))) {
        Get-File "$base/MuseScore_General_License.md" (Join-Path $Sounds 'MuseScore_General_License.md')
      }
    }
    'drums' { Copy-Repo 'https://github.com/sfzinstruments/DrumGizmo.MuldjordKit.git' 'MuldjordKit' }
    'piano' {
      if (Test-Installed 'Salamander') { return }
      $tmp = Join-Path $Sounds '.salamander.tar.bz2'
      $dest = Join-Path $Sounds 'Salamander'
      Get-File 'https://archive.org/download/SalamanderGrandPianoV3/SalamanderGrandPianoV3_44.1khz16bit.tar.bz2' $tmp
      if (-not $DryRun) { New-Item -ItemType Directory -Force $dest | Out-Null }
      Invoke-Step 'tar.exe' @('-xjf', $tmp, '-C', $dest)
      if (-not $DryRun) { Remove-Item -Force $tmp }
    }
    'impulses' {
      $emt = Join-Path $Sounds 'impulses\emt140'
      if (-not (Test-Installed 'impulses\emt140')) {
        if (-not $DryRun) { New-Item -ItemType Directory -Force $emt | Out-Null }
        foreach ($tone in 'bright', 'medium', 'dark') {
          foreach ($n in 1..5) {
            $f = "emt_140_${tone}_${n}.wav"
            Get-File "https://raw.githubusercontent.com/oramics/sampled/master/IR/EMT140-Plate/samples/$f" (Join-Path $emt $f)
          }
        }
      }
      if (-not (Test-Installed 'impulses\voxengo')) {
        $zip = Join-Path $Sounds '.voxengo.zip'
        $tmpDir = Join-Path $Sounds '.voxengo'
        $vox = Join-Path $Sounds 'impulses\voxengo'
        Get-File 'https://www.voxengo.com/files/impulses/IMreverbs.zip' $zip
        Write-Host "+ unpack $zip and move the .wav files and license.txt to $vox"
        if (-not $DryRun) {
          Expand-Archive -Force $zip $tmpDir
          New-Item -ItemType Directory -Force $vox | Out-Null
          Get-ChildItem -Recurse -File $tmpDir | Where-Object { $_.Extension -eq '.wav' -or $_.Name -like 'license*' } |
            Move-Item -Force -Destination $vox
          Remove-Item -Recurse -Force $zip, $tmpDir
        }
      }
    }
    'orchestra' { Copy-Repo 'https://github.com/sgossner/VSCO-2-CE.git' 'VSCO2CE' 'SFZ' }
    'sax' {
      Copy-Repo 'https://github.com/sfzinstruments/MTG.SoloSax.git' 'MTG_SoloSax'
      Copy-Repo 'https://github.com/sfzinstruments/karoryfer.weresax.git' 'Weresax'
    }
    'tuba' { Copy-Repo 'https://github.com/sfzinstruments/karoryfer.war-tuba.git' 'WarTuba' }
    'banjo' { Copy-Repo 'https://github.com/sfzinstruments/FlameStudios.Kay5StringBanjo.git' 'Kay5StringBanjo' }
    'jazzdrums' { Copy-Repo 'https://github.com/sfzinstruments/virtuosity_drums.git' 'VirtuosityDrums' }
    default { throw "unknown library '$Name' (choose from: $($All -join ', '), all)" }
  }
}

if ($List) {
  foreach ($l in $All) { Write-Host ('  {0,-10} {1}' -f $l, $Descriptions[$l]) }
  Write-Host "  (no arguments = $($Default -join ' '); 'all' = every library above)"
  return
}

$want = @()
foreach ($a in $Libraries) {
  if ($a -eq 'all') { $want += $All } else { $want += $a }
}
if ($want.Count -eq 0) { $want = $Default }

if (-not $DryRun) { New-Item -ItemType Directory -Force $Sounds | Out-Null }
foreach ($l in $want) { Get-Library $l }

Write-Host ''
Write-Host "Done. Installed libraries are in $Sounds."
Write-Host 'Electric guitar and bass (METAL-GTX, Standard Bass V2 by Unreal Instruments) must be downloaded by hand:'
Write-Host 'see "Manual downloads" in sounds\CREDITS.md. Check what the engine sees with:'
Write-Host '  .\target\release\agent-music.exe run examples\list_sounds.json'
