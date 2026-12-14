class Sleepytoken < Formula
  desc "Spend leftover AI coding agent tokens overnight on ideas from your notes"
  homepage "https://github.com/erkamyaman/sleepytoken"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/erkamyaman/sleepytoken/archive/refs/tags/v1.1.0.tar.gz"
      sha256 "f75b7e2cb2f2f948051a370503535ee97c435b4e5999e90df1d274f6e2a7b95a"
    end

    on_intel do
      url "https://github.com/erkamyaman/sleepytoken/releases/download/v1.0.4/sleepytoken-v1.0.4-x86_64-apple-darwin.tar.gz"
      sha256 "0d6c146ca7c4e5cd491520d255b71cb30be0966553b41d4ba92fe74ccc5b3e54"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/erkamyaman/sleepytoken/releases/download/v1.0.4/sleepytoken-v1.0.4-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "260d9f10ed594e7b41d0278b3426c8d9f2cca6201bb7b758dfea7a613604e977"
    end

    on_intel do
      url "https://github.com/erkamyaman/sleepytoken/releases/download/v1.0.4/sleepytoken-v1.0.4-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "615b6ecd92eaf1e2decd738162bb6ecd7e4fcd31469c566cc35c0a6a59c3d568"
    end
  end

  def install
    bin.install "sleepytoken"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/sleepytoken --version")
  end
end
