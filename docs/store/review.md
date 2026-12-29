# App Review notes

The release build is a native viewer for files selected by the user. It includes no books, bookstore, public catalogue, web sources, registration, ads, subscriptions or in-app purchases. The artwork on the empty shelf is decorative. The screenshots show locally imported test documents. These files are not bundled with the app.

## Local reading

1. Put a personal TXT, reflowable EPUB, CBZ or image ZIP file in Files. A UTF-8 TXT file with several paragraphs will do.
2. Launch the app. Tap “选择文件” or the plus button and select the file. Tap the book on the shelf.
3. Use the left and right page controls or swipe. Tap the bookmark icon. Use the list icon to navigate. Return to the shelf, close and reopen the app, then resume the book.
4. Tap the information icon on the shelf to read the privacy summary or open the privacy policy. Reading works without a network connection or an account.

## Optional private sync for the Online build

The developer does not operate a public sync service. Users can connect to an instance of Reign with the Rime service installed. Each account has a separate personal library. Use only the test instance, credentials and documents provided privately for review.

1. Tap the cloud icon, enter the supplied account address and tap “在浏览器登录”. Authorize the test account in the system browser and return to the app.
2. Check the account. Sync and “在这台设备保持登录” are both off by default. Enable “同步书库” to merge the entire test library, including original files, progress, bookmarks and notes. A local network permission prompt may appear for a private network.
3. Tap “立即同步” to refresh. Turn off “同步书库” to pause. If you opt into “在这台设备保持登录”, the device keychain protects the authorization and the app remembers whether sync is enabled. Tap “退出登录” to clear it. Files remain available on the device.

## Internal checklist for the submitter

Remove this section before submission. For Offline remove the sync section, references to sync in metadata and any account instructions. For Online provide an isolated account and a working account endpoint reachable on a review device. Test sign-in, authorization and transfer from an external network. A localhost URL on the developer's computer is inaccessible to reviewers. Check each label against the submitted language and build. Keep personal libraries and production credentials out of all review materials.
