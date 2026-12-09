class Sleepytoken < Formula
  desc "Spend leftover AI coding agent tokens overnight on ideas from your notes"
  homepage "https://github.com/erkamyaman/sleepytoken"
  version "1.0.3"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/erkamyaman/sleepytoken/releases/download/v1.0.3/sleepytoken-v1.0.3-aarch64-apple-darwin.tar.gz"
      sha256 "ebdd518295a211e4d07e4467e4c61199cd369aab082a6670d241d6f9da67219b"
    end

    on_intel do
      url "https://github.com/erkamyaman/sleepytoken/releases/download/v1.0.3/sleepytoken-v1.0.3-x86_64-apple-darwin.tar.gz"
      sha256 "9433468ec431da63b1476d1514bcda1a341d978122312523b52ad42d65017627"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/erkamyaman/sleepytoken/releases/download/v1.0.3/sleepytoken-v1.0.3-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "d9002ac0871e0685ab62bb384cb80208d7c8e1f0491cb765cc88c4e34c6d20f5"
    end

    on_intel do
      url "https://github.com/erkamyaman/sleepytoken/releases/download/v1.0.3/sleepytoken-v1.0.3-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "cf2541f5676fb235b9a0cf6ad53b783a572b5a3750e688971800364ab6637adb"
    end
  end

  def install
    bin.install "sleepytoken"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/sleepytoken --version")
  end
end
