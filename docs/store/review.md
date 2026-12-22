# App Review notes

The release build is a native viewer for files selected by the user. It includes no books, bookstore, public catalogue, web sources, registration, ads, subscriptions or in-app purchases. The artwork on the empty shelf is decorative. The screenshots show locally imported test documents. These files are not bundled with the app.

## Local reading

1. Put a personal TXT, reflowable EPUB, CBZ or image ZIP file in Files. A UTF-8 TXT file with several paragraphs will do.
2. Launch the app. Tap “选择文件” or the plus button and select the file. Tap the book on the shelf.
3. Use the left and right page controls or swipe. Tap the bookmark icon. Use the list icon to navigate. Return to the shelf, close and reopen the app, then resume the book.
4. Tap the information icon on the shelf to read the privacy summary or open the privacy policy. Reading works without a network connection or an account.

## Optional private sync

The developer does not operate a sync service for customers. Users may run an instance of the open-source rRead server. A server represents one private library. Reviewers should only use the isolated instance and test files supplied for review.

Tap the cloud icon on the shelf and select the review JSON from Files. Confirm the server address before continuing. This uploads the entire local test library and downloads the files from that private server. Bookmarks and reading positions are also synchronised. The sync menu offers “断开连接” to disconnect. The connection is held only during this app session. A local network permission prompt may appear when the chosen instance is on a local network.

## Internal checklist for the submitter

Remove this section before submission. Supply a working, isolated HTTPS test server and its JSON file privately to App Review. Include any necessary steps for accessing the test material. Confirm that names and buttons match the submitted language and build. Do not include a customer's data or a production access token.
