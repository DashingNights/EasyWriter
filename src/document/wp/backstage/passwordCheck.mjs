export const ENCRYPT_HELP = 'Word asks for this password when it opens the copy. The file here has no password, and a lost password cannot be recovered.';
export const ENTER_A_PASSWORD = 'Enter a password.';
export const DO_NOT_MATCH = 'The passwords do not match.';

export function checkPassword(password, again) {
  if (!password) return { field: 'password', message: ENTER_A_PASSWORD };
  if (password !== again) return { field: 'confirm', message: DO_NOT_MATCH };
  return null;
}
