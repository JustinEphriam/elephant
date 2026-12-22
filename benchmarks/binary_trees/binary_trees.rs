use std::env;

enum Tree {
    Leaf,
    Node(Box<Tree>, Box<Tree>),
}

fn make_tree(depth: i32) -> Tree {
    if depth == 0 {
        Tree::Node(Box::new(Tree::Leaf), Box::new(Tree::Leaf))
    } else {
        Tree::Node(Box::new(make_tree(depth - 1)), Box::new(make_tree(depth - 1)))
    }
}

fn check_tree(t: &Tree) -> i64 {
    match t {
        Tree::Leaf => 0,
        Tree::Node(left, right) => 1 + check_tree(left) + check_tree(right),
    }
}

fn main() {
    let n = env::args()
        .nth(1)
        .and_then(|s| s.parse::<i32>().ok())
        .unwrap_or(18);
    let min_depth = 4;
    let max_depth = (min_depth + 2).max(n);
    let stretch_depth = max_depth + 1;

    let stretch = make_tree(stretch_depth);
    println!("stretch tree of depth {}\t check: {}", stretch_depth, check_tree(&stretch));

    let long_lived = make_tree(max_depth);

    let mut depth = min_depth;
    while depth <= max_depth {
        let iterations = 1usize << (max_depth - depth + min_depth);
        let mut total = 0i64;
        for _ in 0..iterations {
            let t = make_tree(depth);
            total += check_tree(&t);
        }
        println!("{}\t trees of depth {}\t check: {}", iterations, depth, total);
        depth += 2;
    }

    println!("long lived tree of depth {}\t check: {}", max_depth, check_tree(&long_lived));
}
