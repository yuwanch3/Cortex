use clap::{Parser, Subcommand, ValueEnum};

#[derive(Debug, Parser)]
#[command(
    name = "cortex",
    version,
    about = "Cortex — brankas konteks lokal untuk AI",
    long_about = None
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Membuat folder vault dan token
    Init,

    /// Mendaftarkan extension yang boleh menyambung ke daemon
    Pair {
        /// Id extension, contoh: abcdefghijklmnopabcdefghijklmnop
        extension_id: String,
    },

    /// Membuat dokumen baru di profiles/ atau projects/
    Add {
        /// Id dokumen (huruf kecil, angka, dan '-')
        id: String,

        /// Judul dokumen (default: id)
        #[arg(long)]
        title: Option<String>,

        /// Jenis dokumen
        #[arg(long = "type", value_enum, default_value = "profile")]
        kind: KindArg,

        /// Tag dipisah koma, contoh: --tags react,coding
        #[arg(long, value_delimiter = ',')]
        tags: Vec<String>,

        /// Isi dokumen; jika tidak diberikan, dibaca dari stdin
        #[arg(long, allow_hyphen_values = true)]
        content: Option<String>,
    },

    /// Melihat daftar dokumen
    List,

    /// Mencari dokumen (maksimal 5 hasil)
    Search {
        /// Kata atau frasa yang dicari
        #[arg(required = true)]
        query: Vec<String>,
    },

    /// Menampilkan file Markdown dokumen
    Show {
        /// Id dokumen
        id: String,
    },

    /// Menyalin isi dokumen ke clipboard
    Copy {
        /// Id dokumen
        id: String,
    },

    /// Melihat usulan yang menunggu persetujuan
    Inbox,

    /// Menyetujui usulan Inbox ke-n
    Approve {
        /// Nomor urut di `cortex inbox` (mulai dari 1)
        n: usize,
    },

    /// Menolak usulan Inbox ke-n
    Reject {
        /// Nomor urut di `cortex inbox` (mulai dari 1)
        n: usize,
    },

    /// Membangun ulang indeks SQLite dari file Markdown
    Reindex,

    /// Menjalankan daemon WebSocket untuk extension
    Serve,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum KindArg {
    Profile,
    Project,
}
