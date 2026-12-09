import fs from 'node:fs'
import path from 'node:path'

const [version, sumsPathArg, outPathArg] = process.argv.slice(2)
if (!version || !sumsPathArg || !outPathArg) {
  console.error('usage: node scripts/homebrew-formula.mjs <version> <SHA256SUMS> <out file>')
  process.exit(2)
}

const cleanVersion = version.replace(/^v/, '')
const sumsPath = path.resolve(sumsPathArg)
const outPath = path.resolve(outPathArg)

const targets = {
  darwinArm64: `sleepytoken-v${cleanVersion}-aarch64-apple-darwin.tar.gz`,
  darwinX64: `sleepytoken-v${cleanVersion}-x86_64-apple-darwin.tar.gz`,
  linuxArm64: `sleepytoken-v${cleanVersion}-aarch64-unknown-linux-gnu.tar.gz`,
  linuxX64: `sleepytoken-v${cleanVersion}-x86_64-unknown-linux-gnu.tar.gz`,
}

const checksums = new Map()
for (const line of fs.readFileSync(sumsPath, 'utf8').split(/\r?\n/)) {
  const trimmed = line.trim()
  if (!trimmed) continue
  const match = trimmed.match(/^([a-fA-F0-9]{64})\s+\*?(.+)$/)
  if (match) {
    checksums.set(path.basename(match[2].trim()), match[1].toLowerCase())
  }
}

const resolved = {}
for (const [key, filename] of Object.entries(targets)) {
  const sha = checksums.get(filename)
  if (!sha) {
    console.error(`missing sha256 for ${filename} in ${sumsPath}`)
    process.exit(1)
  }
  resolved[key] = {
    url: `https://github.com/erkamyaman/sleepytoken/releases/download/v${cleanVersion}/${filename}`,
    sha256: sha,
  }
}

const formula = `class Sleepytoken < Formula
  desc "Spend leftover AI coding agent tokens overnight on ideas from your notes"
  homepage "https://github.com/erkamyaman/sleepytoken"
  version "${cleanVersion}"
  license "MIT"

  on_macos do
    on_arm do
      url "${resolved.darwinArm64.url}"
      sha256 "${resolved.darwinArm64.sha256}"
    end

    on_intel do
      url "${resolved.darwinX64.url}"
      sha256 "${resolved.darwinX64.sha256}"
    end
  end

  on_linux do
    on_arm do
      url "${resolved.linuxArm64.url}"
      sha256 "${resolved.linuxArm64.sha256}"
    end

    on_intel do
      url "${resolved.linuxX64.url}"
      sha256 "${resolved.linuxX64.sha256}"
    end
  end

  def install
    bin.install "sleepytoken"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/sleepytoken --version")
  end
end
`

fs.mkdirSync(path.dirname(outPath), { recursive: true })
fs.writeFileSync(outPath, formula)
console.log(outPath)
