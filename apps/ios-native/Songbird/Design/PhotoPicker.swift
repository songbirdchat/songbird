import PhotosUI
import SwiftUI

/// This account's photo with the camera badge: choose a photo, or take it away (ON-7, SET-5).
struct ProfilePhotoPicker: View {
    let name: String
    var size: CGFloat = 96
    @State private var item: PhotosPickerItem?
    @State private var picking = false
    @State private var busy = false
    @Environment(\.sb) private var sb

    var body: some View {
        let model = AppModel.shared
        let photo = model.myPhoto
        Menu {
            Button { picking = true } label: { Label(photo == nil ? "Choose a photo" : "Choose another photo", systemImage: "photo") }
            if photo != nil {
                Button(role: .destructive) {
                    Task { busy = true; await model.removePhoto(); busy = false }
                } label: { Label("Remove photo", systemImage: "trash") }
            }
        } label: {
            ZStack(alignment: .bottomTrailing) {
                Avatar(name: name, id: model.me ?? Data(), size: size, photo: photo)
                    .overlay { if busy { ProgressView().tint(.white).frame(width: size, height: size).background(.black.opacity(0.35), in: Circle()) } }
                Glyph(.camera, size: 16)
                    .foregroundStyle(sb.onPrimary)
                    .frame(width: 32, height: 32)
                    .background(sb.primary, in: Circle())
                    .overlay(Circle().strokeBorder(sb.bg, lineWidth: 2))
            }
        }
        .accessibilityLabel(photo == nil ? "Add a photo" : "Change your photo")
        .photosPicker(isPresented: $picking, selection: $item, matching: .images, photoLibrary: .shared())
        .onChange(of: item) { _, new in
            guard let new else { return }
            Task {
                busy = true
                defer { busy = false; item = nil }
                guard let data = try? await new.loadTransferable(type: Data.self), let image = UIImage(data: data) else {
                    toast("That photo couldn't be read.")
                    return
                }
                await model.setPhoto(image)
            }
        }
    }
}
