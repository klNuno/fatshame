# Security

## Report a problem

Use [a private report](https://github.com/klNuno/fatshame/security/advisories/new)
rather than an issue. Only the latest release gets fixes.

## What fatshame touches

- As administrator on Windows, it opens NTFS volumes for reading and parses
  their file table. A damaged or hostile drive that crashes it, or makes it read
  outside the table, is worth a report.
- A scan only reads. The one change fatshame makes to your files is to move what
  you picked to the Recycle Bin or the Trash, after a question. When the Recycle
  Bin cannot hold a file, Windows warns, then deletes it for good if you accept.
  A way around a question, or around the refusal of system folders, is worth a
  report.
- It opens no network connection.
- It keeps one settings file, with the theme and the language.

## What it does not protect against

The programs are not signed with a paid certificate. Compare a download with
the `SHA256SUMS.txt` of its release.
